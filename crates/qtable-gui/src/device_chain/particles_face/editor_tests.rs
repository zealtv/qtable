//! The open editor: its places, how a message fits its line, and every edit made by hand in the window.
use super::editor::{self, Place};
use super::messages::{self, DISPLAY, Fitted, Part, ROOM, Value, Written};
use super::tests::set;
use super::view::Shown;
use super::*;
use crate::control::measure::{self, Face};
use crate::control::path_field::{Ownership, Segment};
use crate::control_focus::{ControlOwner, View};
use crate::device_chain::typing_tests::{self, Window};
use crate::messages::Message;
use crate::style::detail;
use ParticleOutput::{End, Start, Update};
use iced::keyboard::{Key, key::Named};
use iced::{Pixels, Point, Rectangle, Size};
use qtable_engine::model::{
    FieldType, NewDevice, OscAddress, OscArgument, ParticleForm, ParticleParameter as P,
    PointField, TemplateArgument,
};

fn app() -> (App, DeviceId) {
    let (mut app, id) = typing_tests::device(NewDevice::Particles);
    let _ = crate::update::update(&mut app, Message::CheckFieldFocus);
    assert!(app.project().device(id).unwrap().1.expanded);
    (app, id)
}

/// The whole device in a window wide enough for it.
fn window() -> (Window, DeviceId) {
    let (app, id) = app();
    (Window::new(app).sized(Size::new(1900.0, 900.0)), id)
}

fn settings(app: &App, id: DeviceId) -> &ParticlesSettings {
    &particles_of(app, id).unwrap().1.settings
}

fn shown(app: &App, id: DeviceId) -> Shown<'_> {
    let (track, particles) = particles_of(app, id).unwrap();
    Shown {
        app,
        device: app.project().device(id).unwrap().1,
        particles,
        track,
        location: View::Track,
    }
}

fn change(app: &mut App, id: DeviceId, by: impl FnOnce(&mut ParticlesSettings)) {
    let landed = edit_settings(app, id, None, |settings| {
        by(settings);
        Ok(())
    });
    assert!(landed, "{:?}", app.status.message());
}

fn key(id: DeviceId, field: ParticlesField) -> DraftKey {
    DraftKey::Particles(id, field)
}

fn control(id: DeviceId, field: ParticlesField) -> ControlId {
    ControlId::field(View::Track, key(id, field))
}

fn named(id: DeviceId, name: &'static str) -> ControlId {
    ControlId::action(View::Track, name, ControlOwner::Device(id))
}

fn argument(id: DeviceId, output: ParticleOutput, at: usize, name: &'static str) -> ControlId {
    let key = key(id, ParticlesField::Constant(output, at));
    ControlId::field_action(View::Track, key, name)
}

/// The middle of a part on the display, in the window.
fn part_at(window: &Window, id: DeviceId, output: ParticleOutput, part: Part) -> Point {
    let own = editor::SETTINGS[0].2.field();
    let corner = window.bounds(control(id, ParticlesField::XMin)).position()
        - (own.position() - Point::ORIGIN);
    let row = ParticleOutput::ALL
        .iter()
        .position(|o| *o == output)
        .unwrap() as f32;
    let line = messages::line(shown(&window.app, id), output);
    let from = 134.0 + 89.0;
    let x = match (part, &line) {
        (Part::Name, _) | (_, None) => 134.0 + 40.0,
        (Part::Address, Some(line)) => from + line.address_width / 2.0,
        (Part::Argument(at), Some(line)) => from + line.boxes[at].1 + line.boxes[at].2 / 2.0,
    };
    assert!(x < DISPLAY.x + DISPLAY.width, "it stands on the display");
    Point::new(corner.x + x, corner.y + DISPLAY.y + 4.0 + 22.0 * row + 11.0)
}

fn click(window: &mut Window, id: DeviceId, output: ParticleOutput, part: Part) {
    let at = part_at(window, id, output, part);
    window.click(at);
    assert_eq!(messages::chosen(&window.app, id), Some((output, part)));
}

fn press(window: &mut Window, control: ControlId) {
    let at = window.bounds(control).center();
    window.click(at);
}

/// Types over what a field holds, and lands it.
fn type_over(window: &mut Window, field: ControlId, text: &str) {
    let at = window.bounds(field).center();
    window.click(at);
    // The first key in a number replaces what it holds; in text, what it holds goes first.
    window.key(Key::Named(Named::End));
    for _ in 0..40 {
        window.key(Key::Named(Named::Backspace));
    }
    window.type_text(text);
    window.key(Key::Named(Named::Enter));
}

/// A row of an open list.
const ROW: f32 = 11.0 * 1.3 + 4.0;

/// Opens a dropdown and presses its option. Near the window's foot the list opens upward.
fn pick(window: &mut Window, dropdown: ControlId, (option, of): (usize, usize)) {
    let at = window.bounds(dropdown);
    window.click(at.center());
    assert!(window.covered(), "its list is open");
    let up = (of - option) as f32 - 0.5;
    let row = Point::new(at.center_x(), at.y - ROW * up);
    window.click(row);
}

fn apart(places: &[Rectangle]) {
    for (at, place) in places.iter().enumerate() {
        for other in &places[at + 1..] {
            assert!(place.intersection(other).is_none(), "{place:?} {other:?}");
        }
    }
}

fn plain(words: &str) -> f32 {
    measure::width(words, Face::canvas(detail::TEXT_SIZE as f32))
}

// --- its places ----------------------------------------------------------------------------------

#[test]
fn rail_and_panel_share_four_rows_and_nothing_in_them_overlaps() {
    let rail = editor::SETTINGS.map(|(_, _, place)| place);
    let mut all: Vec<Rectangle> = rail.iter().flat_map(|p| [p.label(), p.field()]).collect();
    all.push(at_rule(125.0));
    all.extend(editor::FIRST_ROW);
    all.push(DISPLAY);
    all.push(at_rule(646.0));
    let body = Rectangle::with_size(Size::new(editor::WIDTH, detail::DEVICE_BODY_HEIGHT));
    for last in editor::LAST_ROWS {
        let mut all = all.clone();
        all.extend(last);
        apart(&all);
        assert!(all.iter().all(|place| place.is_within(&body)));
        // The last fields end where the face's foot line does.
        let foot = layout::FOOT;
        assert!(
            last.iter()
                .all(|p| p.height == detail::CONTROL_HEIGHT
                    && p.y + p.height == foot.y + foot.height)
        );
    }
    let row = |place: Place| place.field().y;
    assert_eq!(row(rail[0]), editor::FIRST_ROW[0].y);
    assert_eq!(row(rail[6]), editor::LAST_ROWS[0][0].y);
    // The panel keeps one right edge.
    let right = |place: Rectangle| place.x + place.width;
    let edge = right(DISPLAY);
    assert_eq!([right(editor::CAPTION), right(editor::WHICH)], [edge; 2]);
    assert!(
        editor::LAST_ROWS
            .iter()
            .all(|row| right(*row.last().unwrap()) == edge)
    );
}

fn at_rule(x: f32) -> Rectangle {
    editor::at(x, 0.0, 1.0, detail::DEVICE_BODY_HEIGHT)
}

#[test]
fn every_word_in_the_editor_fits_its_place() {
    for (_, label, place) in editor::SETTINGS {
        assert!(plain(label) <= place.width, "{label}");
    }
    for part in layout::OUTPUT {
        let (label, _) = part.label.unwrap();
        assert!(plain(part.name) <= label.width, "{}", part.name);
    }
    assert!(plain("Argument 16 of 16") <= editor::WHICH.width);
    let on = [None, Some(Update), Some(Start), Some(End)].map(|o| (o, true));
    let off = [Some(Start), Some(End)].map(|o| (o, false));
    for (output, on) in on.into_iter().chain(off) {
        let words = editor::sentence(output, on);
        let place = editor::sentence_place(output.is_some() && on);
        assert!(plain(words) <= place.width, "{words}: {}", plain(words));
    }
    // The most it can say, in both forms.
    let (mut app, id) = app();
    set(&mut app, id, P::Count, 64.0);
    set(&mut app, id, P::Rate, 59.99);
    let caption = |app: &App| foot::messages_a_second(shown(app, id));
    assert_eq!(
        caption(&app),
        "64 points × 59.99 Hz = up to 3839.4 messages a second"
    );
    assert!(plain(&caption(&app)) <= editor::CAPTION.width);
    for (rate, says) in [
        (1.0, "1 point × 1 Hz = up to 1 message a second"),
        (1.4, "1 point × 1.4 Hz = up to 1.4 messages a second"),
    ] {
        set(&mut app, id, P::Count, 1.0);
        set(&mut app, id, P::Rate, rate);
        assert_eq!(caption(&app), says);
    }
    set(&mut app, id, P::Count, 64.0);
    set(&mut app, id, P::Rate, 59.99);
    change(&mut app, id, |settings| {
        settings.form = ParticleForm::Frame;
        let x = TemplateArgument::point(PointField::X);
        settings.update.arguments = vec![x; 7];
    });
    assert_eq!(caption(&app), "1 message of 449 arguments × 59.99 Hz");
    assert!(plain(&caption(&app)) <= editor::CAPTION.width);
}

#[test]
fn rate_and_keep_alive_read_their_unit() {
    let units = layout::OUTPUT.map(|part| layout::around(part.parameter));
    assert_eq!(units, [["", " Hz"]; 2]);
}

// --- a message on its line --------------------------------------------------------------------------

fn written(address: &[(&str, Ownership)], values: &[&str]) -> Written {
    let segments = address
        .iter()
        .map(|(path, own)| Segment::new("", *path, *own));
    let value = |text: &&str| {
        let point = text.strip_prefix('•');
        Value {
            text: point.unwrap_or(text).to_owned(),
            point: point.is_some(),
        }
    };
    Written {
        address: segments.collect(),
        values: values.iter().map(value).collect(),
    }
}

fn reads(line: &Fitted) -> String {
    let address: String = line.address.iter().map(|(s, _)| s.as_str()).collect();
    let boxes = line.boxes.iter().map(|(value, ..)| value.text.as_str());
    std::iter::once(address.as_str())
        .chain(boxes)
        .collect::<Vec<_>>()
        .join(" ")
}

const TRACK: (&str, Ownership) = ("/room1", Ownership::Parent);
const SIXTEEN: [&str; 16] = [
    "•id",
    "•slot",
    "left wall of the long hall",
    "•x",
    "•y",
    "•size",
    "•vx",
    "•vy",
    "1",
    "0.5",
    "true",
    "•x",
    "•y",
    "entrance",
    "•size",
    "255",
];

/// The boxes stand in order, apart from each other, within the room.
fn stands(line: &Fitted, room: f32) {
    let mut end = line.address_width;
    for (value, x, width) in &line.boxes {
        assert!(*x >= end + 2.0, "{value:?} at {x}, after {end}");
        assert!(!value.text.is_empty());
        let words = measure::width(&value.text, Face::value(Pixels(detail::TEXT_SIZE as f32)));
        assert!(words <= *width, "{value:?} in {width}");
        end = x + width;
    }
    assert!(end <= room, "{end} of {room}: {}", reads(line));
}

#[test]
fn a_line_too_long_gives_up_when_it_goes_then_the_addresss_front_then_its_gaps_then_letters() {
    let when = "every point, every tick";
    let own = |path| (path, Ownership::Own);
    let short = written(&[TRACK, own("/pt")], &["•id", "•x", "•y", "•size", "1"]);
    let all = messages::fit(&short, when, ROOM);
    assert_eq!(reads(&all), "/room1/pt id x y size 1");
    assert!(all.when && !all.close);
    stands(&all, ROOM);
    let least = all.end();

    let less = messages::fit(&short, when, least);
    assert_eq!(reads(&less), reads(&all));
    assert!(!less.when && !less.close, "when it goes is the first to go");

    let less = messages::fit(&short, when, least - 1.0);
    assert_eq!(reads(&less), "…/pt id x y size 1");
    assert!(!less.close);
    stands(&less, least - 1.0);
    let dim = &less.address[0];
    assert_eq!(dim, &("…".to_owned(), Ownership::Inherited));

    let room = less.end() - 1.0;
    let less = messages::fit(&short, when, room);
    assert!(less.close, "the boxes close up");
    assert!(
        reads(&less).ends_with("/pt id x y size 1"),
        "{}",
        reads(&less)
    );
    stands(&less, room);

    let long = written(
        &[TRACK, own("/pt")],
        &["•id", "left wall of the long hall", "•x"],
    );
    let less = messages::fit(&long, when, 120.0);
    assert!(less.close);
    assert_eq!(less.boxes[0].0.text, "id", "only the widest shorten");
    assert!(less.boxes[1].0.text.ends_with('…'), "{}", reads(&less));
    stands(&less, 120.0);
}

#[test]
fn sixteen_arguments_on_a_long_address_all_stand_on_the_line() {
    let own = ("/stage/left/points", Ownership::Own);
    let line = messages::fit(&written(&[TRACK, own], &SIXTEEN), "", ROOM);
    assert_eq!(line.boxes.len(), 16);
    assert!(line.close);
    stands(&line, ROOM);
    assert!(reads(&line).starts_with("…/points id "), "{}", reads(&line));
    // An address with one long part by itself is cut at its front, and leaves every box some room.
    let own = "/an-address-of-one-part-that-is-longer-than-the-whole-of-the-line-it-would-stand-on";
    let line = messages::fit(&written(&[(own, Ownership::Own)], &SIXTEEN), "", ROOM);
    stands(&line, ROOM);
    assert!(
        line.boxes.iter().all(|(_, _, width)| *width >= 9.0),
        "{line:?}"
    );
    // No argument at all.
    let line = messages::fit(&written(&[(own, Ownership::Own)], &[]), "", ROOM);
    stands(&line, ROOM);
}

#[test]
fn the_line_reads_what_is_being_typed() {
    let (mut app, id) = app();
    let line = |app: &App| reads(&messages::line(shown(app, id), Update).unwrap());
    assert_eq!(line(&app), "/pt id x y size 1");
    let draft = |field, text: &str| Action::Draft(key(id, field), text.into());
    let _ = update(&mut app, draft(ParticlesField::Address(Update), "/dots"));
    let _ = update(&mut app, draft(ParticlesField::Constant(Update, 4), "27"));
    assert_eq!(line(&app), "/dots id x y size 27");
    assert_eq!(
        settings(&app, id).update,
        ParticlesSettings::default().update
    );
    assert!(
        messages::line(shown(&app, id), Start).is_none(),
        "it is off"
    );
}

#[test]
fn a_refused_draft_leaves_the_line_reading_what_is_sent() {
    let (mut window, id) = window();
    let line = |window: &Window| reads(&messages::line(shown(&window.app, id), Update).unwrap());
    let sent = line(&window);
    let argument = ParticlesField::Constant(Update, 4);
    let address = ParticlesField::Address(Update);
    for (part, field, refused, typing) in [
        (Part::Argument(4), argument, "abc", "/pt id x y size abcd"),
        (
            Part::Address,
            address,
            "/two words",
            "/two wordsd id x y size 1",
        ),
    ] {
        click(&mut window, id, Update, part);
        type_over(&mut window, control(id, field), refused);
        assert!(window.app.drafts.errors.contains_key(&key(id, field)));
        assert_eq!(line(&window), sent, "{refused}");
        // The field keeps the text, and the next key types on from it.
        let more = format!("{refused}d");
        let _ = update(&mut window.app, Action::Draft(key(id, field), more));
        assert_eq!(line(&window), typing);
    }
}

// --- every edit, by hand ---------------------------------------------------------------------------

#[test]
fn the_rail_takes_the_room_its_units_the_seed_and_the_id_offset() {
    let (mut window, id) = window();
    for (field, text) in [
        (ParticlesField::XMax, "20"),
        (ParticlesField::XMin, "-5"),
        (ParticlesField::YMax, "12.5"),
        (ParticlesField::YMin, "2"),
        (ParticlesField::Units, "px"),
        (ParticlesField::Seed, "7"),
        (ParticlesField::IdOffset, "100"),
    ] {
        type_over(&mut window, control(id, field), text);
    }
    let settings = settings(&window.app, id);
    let bounds = settings.bounds;
    assert_eq!([bounds.x_min, bounds.x_max], [-5.0, 20.0]);
    assert_eq!([bounds.y_min, bounds.y_max], [2.0, 12.5]);
    assert_eq!(settings.units, "px");
    assert_eq!((settings.seed, settings.id_offset), (7, 100));
}

#[test]
fn form_rate_and_keep_alive_change_from_the_first_row() {
    let (mut window, id) = window();
    pick(&mut window, named(id, "particles-form"), (1, 2));
    assert_eq!(settings(&window.app, id).form, ParticleForm::Frame);
    let rate = |p| control(id, ParticlesField::Parameter(p));
    type_over(&mut window, rate(P::Rate), "50");
    type_over(&mut window, rate(P::KeepAlive), "2");
    let values = &particles_of(&window.app, id).unwrap().1.values;
    assert_eq!((values.rate, values.keep_alive), (50.0, 2.0));
}

#[test]
fn start_and_end_go_on_and_off_at_the_head_of_their_lines_and_update_stays_on() {
    let (mut window, id) = window();
    let on = |window: &Window| {
        let settings = settings(&window.app, id);
        (settings.start.is_some(), settings.end.is_some())
    };
    assert_eq!(on(&window), (false, true));
    press(&mut window, named(id, "particles-start-on"));
    press(&mut window, named(id, "particles-end-on"));
    assert_eq!(on(&window), (true, false));
    assert_eq!(
        messages::chosen(&window.app, id),
        None,
        "nothing was clicked"
    );
    window.undo();
    assert_eq!(on(&window), (true, true), "a press is one step");
    let before = settings(&window.app, id).clone();
    press(&mut window, named(id, "particles-update-on"));
    assert_eq!(*settings(&window.app, id), before);
    // A message switched off has only its name left to choose.
    click(&mut window, id, Start, Part::Argument(2));
    press(&mut window, named(id, "particles-start-on"));
    assert_eq!(messages::chosen(&window.app, id), Some((Start, Part::Name)));
}

#[test]
fn a_clicked_address_is_typed_and_goes_absolute_below() {
    let (mut window, id) = window();
    for (output, stored) in [(Update, "/dots"), (End, "/gone")] {
        click(&mut window, id, output, Part::Address);
        type_over(
            &mut window,
            control(id, ParticlesField::Address(output)),
            stored,
        );
        let address = |window: &Window| {
            let template = settings(&window.app, id).template(output);
            template.unwrap().address.clone()
        };
        assert_eq!(address(&window), OscAddress::Relative(stored.into()));
        let key = key(id, ParticlesField::Address(output));
        let absolute = ControlId::field_action(View::Track, key, "absolute");
        press(&mut window, absolute);
        assert_eq!(address(&window), OscAddress::Absolute(stored.into()));
        press(&mut window, absolute);
        assert_eq!(address(&window), OscAddress::Relative(stored.into()));
    }
}

#[test]
fn a_clicked_argument_changes_its_source_its_type_and_its_value() {
    let (mut window, id) = window();
    let at = |window: &Window, at: usize| settings(&window.app, id).update.arguments[at].clone();
    click(&mut window, id, Update, Part::Argument(1));
    let sources = PointField::ALL.len() + 1;
    let vx = PointField::ALL.iter().position(|f| *f == PointField::Vx);
    pick(
        &mut window,
        argument(id, Update, 1, "source"),
        (vx.unwrap(), sources),
    );
    assert_eq!(at(&window, 1), TemplateArgument::point(PointField::Vx));
    pick(&mut window, argument(id, Update, 1, "type"), (1, 4));
    let whole = TemplateArgument::Point {
        field: PointField::Vx,
        value_type: FieldType::Int,
    };
    assert_eq!(at(&window, 1), whole);
    pick(
        &mut window,
        argument(id, Update, 1, "source"),
        (sources - 1, sources),
    );
    let constant = |value| TemplateArgument::Constant(value);
    assert_eq!(at(&window, 1), constant(OscArgument::Int(0)));
    type_over(
        &mut window,
        control(id, ParticlesField::Constant(Update, 1)),
        "12",
    );
    assert_eq!(at(&window, 1), constant(OscArgument::Int(12)));
    pick(&mut window, argument(id, Update, 1, "type"), (3, 5));
    type_over(
        &mut window,
        control(id, ParticlesField::Constant(Update, 1)),
        "left wall",
    );
    assert_eq!(
        at(&window, 1),
        constant(OscArgument::String("left wall".into()))
    );
    pick(&mut window, argument(id, Update, 1, "type"), (2, 5));
    press(&mut window, argument(id, Update, 1, "value"));
    assert_eq!(at(&window, 1), constant(OscArgument::Bool(true)));
    pick(&mut window, argument(id, Update, 1, "type"), (4, 5));
    let value = control(id, ParticlesField::Constant(Update, 1));
    type_over(&mut window, value, "#FF8800");
    let orange = qtable_engine::model::Rgba([255, 136, 0, 255]);
    assert_eq!(at(&window, 1), constant(OscArgument::Colour(orange)));
    // A point has no colour to send, so its number goes as a Float.
    pick(
        &mut window,
        argument(id, Update, 1, "source"),
        (vx.unwrap(), sources),
    );
    assert_eq!(at(&window, 1), TemplateArgument::point(PointField::Vx));
}

#[test]
fn an_argument_added_is_shown_and_one_removed_hands_over_to_its_neighbour() {
    let (mut window, id) = window();
    let chosen = |window: &Window| messages::chosen(&window.app, id);
    let count = |window: &Window| settings(&window.app, id).update.arguments.len();
    let add = named(id, "particles-add-argument");
    // From the name, the address and an argument alike.
    for part in [Part::Name, Part::Address, Part::Argument(0)] {
        click(&mut window, id, Update, part);
        let before = count(&window);
        press(&mut window, add);
        assert_eq!(count(&window), before + 1);
        assert_eq!(chosen(&window), Some((Update, Part::Argument(before))));
    }
    click(&mut window, id, Update, Part::Argument(6));
    press(&mut window, argument(id, Update, 6, "remove"));
    assert_eq!(
        chosen(&window),
        Some((Update, Part::Argument(6))),
        "the next"
    );
    press(&mut window, argument(id, Update, 6, "remove"));
    assert_eq!(
        chosen(&window),
        Some((Update, Part::Argument(5))),
        "the last left"
    );
    window.undo();
    assert_eq!(count(&window), 7);
    // The last argument gone leaves the address.
    click(&mut window, id, End, Part::Argument(0));
    press(&mut window, argument(id, End, 0, "remove"));
    assert_eq!(chosen(&window), Some((End, Part::Address)));
}

#[test]
fn a_message_of_sixteen_arguments_is_read_and_edited() {
    let (mut window, id) = window();
    let constant = |value: &str| match value {
        "true" => OscArgument::Bool(true),
        value => value
            .parse()
            .map_or_else(|_| OscArgument::String(value.into()), OscArgument::Int),
    };
    change(&mut window.app, id, |settings| {
        settings.update.address = OscAddress::Relative("/stage/left/points".into());
        let argument = |value: &&str| match value.strip_prefix('•') {
            Some(name) => {
                let field = PointField::ALL.into_iter().find(|f| f.name() == name);
                TemplateArgument::point(field.unwrap())
            }
            None => TemplateArgument::Constant(constant(value)),
        };
        settings.update.arguments = SIXTEEN.iter().map(argument).collect();
    });
    // Each box is under the pointer where the line says, and opens its own settings.
    for at in 0..16 {
        click(&mut window, id, Update, Part::Argument(at));
        window.bounds(argument(id, Update, at, "source"));
    }
    let hall = ParticlesField::Constant(Update, 2);
    click(&mut window, id, Update, Part::Argument(2));
    type_over(
        &mut window,
        control(id, hall),
        "right wall of the long hall",
    );
    let arguments = &settings(&window.app, id).update.arguments;
    assert_eq!(
        arguments[2],
        TemplateArgument::Constant(constant("right wall of the long hall"))
    );
    // One more is refused, and the status bar says why.
    press(&mut window, named(id, "particles-add-argument"));
    assert_eq!(settings(&window.app, id).update.arguments.len(), 16);
    assert_eq!(window.app.status.severity(), crate::status::Severity::Error);
}

#[test]
fn an_address_refused_in_one_message_goes_when_another_part_is_chosen() {
    let (mut window, id) = window();
    let field = ParticlesField::Address(Update);
    click(&mut window, id, Update, Part::Address);
    type_over(&mut window, control(id, field), "/two words");
    assert!(window.app.drafts.errors.contains_key(&key(id, field)));
    click(&mut window, id, Update, Part::Argument(1));
    assert!(!window.app.drafts.errors.contains_key(&key(id, field)));
    assert!(!window.app.drafts.values.contains_key(&key(id, field)));
}

// --- the keyboard ------------------------------------------------------------------------------------

#[test]
fn the_arrows_go_along_a_message_and_between_them_and_return_types() {
    let (mut window, id) = window();
    let chosen = |window: &Window| messages::chosen(&window.app, id);
    let go = |window: &mut Window, named: Named| {
        window.key(Key::Named(named));
        chosen(window)
    };
    assert_eq!(
        go(&mut window, Named::ArrowRight),
        None,
        "nothing is chosen yet"
    );
    click(&mut window, id, Update, Part::Name);
    assert_eq!(
        go(&mut window, Named::ArrowLeft),
        Some((Update, Part::Name))
    );
    assert_eq!(
        go(&mut window, Named::ArrowRight),
        Some((Update, Part::Address))
    );
    for at in [0, 1, 2, 3, 4, 4] {
        assert_eq!(
            go(&mut window, Named::ArrowRight),
            Some((Update, Part::Argument(at)))
        );
    }
    assert_eq!(
        go(&mut window, Named::ArrowDown),
        Some((Start, Part::Name)),
        "it is off"
    );
    assert_eq!(go(&mut window, Named::ArrowDown), Some((End, Part::Name)));
    assert_eq!(
        go(&mut window, Named::ArrowRight),
        Some((End, Part::Address))
    );
    window.key(Key::Named(Named::Enter));
    window.type_text("/x");
    window.key(Key::Named(Named::Enter));
    let end = settings(&window.app, id).end.clone().unwrap();
    assert_eq!(end.address, OscAddress::Relative("/x/pt/clear".into()));
}

#[test]
fn delete_takes_a_chosen_argument_and_the_device_once_its_title_is_pressed() {
    let (mut window, id) = window();
    click(&mut window, id, Update, Part::Argument(0));
    window.key(Key::Named(Named::Delete));
    let arguments = &settings(&window.app, id).update.arguments;
    assert_eq!(arguments[0], TemplateArgument::point(PointField::X));
    assert_eq!(arguments.len(), 4);
    let first = window.bounds(control(id, ParticlesField::XMin));
    window.click(Point::new(first.x + 40.0, first.y - 32.0));
    assert_eq!(messages::chosen(&window.app, id), None);
    window.key(Key::Named(Named::Delete));
    assert!(window.app.project().device(id).is_none());
}

#[test]
fn a_hand_on_the_face_lets_go_of_the_chosen_argument_and_one_in_the_editor_keeps_it() {
    let (mut window, id) = window();
    let place = |window: &Window, parameter: P| {
        window.bounds(control(id, ParticlesField::Parameter(parameter)))
    };
    let count = place(&window, P::Count);
    let up = Point::new(count.x + count.width + 40.0, count.center_y());
    let tabs = place(&window, P::Motion);
    let [cross, _] = super::picture_tests::handles(&mut window, id);
    for (what, at) in [
        ("a dial", place(&window, P::DriftSpeed).center()),
        ("a number", count.center()),
        ("a step key", up),
        ("a key", place(&window, P::Clear).center()),
        ("the cross", cross),
        ("a tab", Point::new(tabs.x + 4.0, tabs.center_y())),
    ] {
        click(&mut window, id, Update, Part::Argument(1));
        window.click(at);
        assert_eq!(messages::chosen(&window.app, id), None, "{what}");
    }
    for (what, control) in [
        ("a bound", control(id, ParticlesField::XMax)),
        ("Rate", control(id, ParticlesField::Parameter(P::Rate))),
    ] {
        click(&mut window, id, Update, Part::Argument(1));
        press(&mut window, control);
        let chosen = messages::chosen(&window.app, id);
        assert_eq!(chosen, Some((Update, Part::Argument(1))), "{what}");
    }
    // So Delete after a hand on the face takes no argument.
    click(&mut window, id, Update, Part::Argument(1));
    window.click(place(&window, P::DriftSpeed).center());
    window.key(Key::Named(Named::Delete));
    assert!(window.app.project().device(id).is_none(), "the device");
    window.undo();
    assert_eq!(settings(&window.app, id).update.arguments.len(), 5);
}

#[test]
fn delete_on_a_chosen_address_or_name_does_nothing_and_the_devices_menu_still_deletes() {
    let (mut window, id) = window();
    let before = window.app.project().clone();
    for output in [Update, Start, End] {
        for part in [Part::Name, Part::Address] {
            if output == Start && part == Part::Address {
                continue;
            }
            click(&mut window, id, output, part);
            for key in [Named::Delete, Named::Backspace] {
                window.key(Key::Named(key));
                let same = *window.app.project() == before;
                assert!(same, "{output:?} {part:?} {key:?}");
            }
            assert_eq!(messages::chosen(&window.app, id), Some((output, part)));
        }
    }
    for part in [Part::Address, Part::Argument(1)] {
        click(&mut window, id, Update, part);
        let title = window.title(id);
        window.choose_in_menu(title, "Delete");
        assert!(window.app.project().device(id).is_none(), "{part:?}");
        window.undo();
        assert!(*window.app.project() == before, "{part:?}: undone");
    }
}

// --- the foot line beside it ---------------------------------------------------------------------------

#[test]
fn while_the_editor_is_open_the_foot_line_leaves_the_message_to_it() {
    use super::foot::Foot;
    let (mut app, id) = app();
    let line = |app: &App| {
        let Shown {
            device,
            particles,
            track,
            ..
        } = shown(app, id);
        let standing = super::display::standing(app, device, particles, track);
        super::foot::line(app, device, particles, track, standing)
    };
    assert_eq!(
        line(&app),
        Foot::Nothing("Held: nothing is sent until Play")
    );
    app.snapshot.playing = true;
    assert_eq!(
        line(&app),
        Foot::Much("3 points × 25 Hz = up to 75 a second".into())
    );
    let points = super::tests::view_of(1, &[(1.0, 2.0, 1.0), (3.0, 4.0, 1.0)]);
    let read = qtable_engine::points::ViewRead::View(points);
    app.points.absorb(id, read);
    let _ = update(&mut app, Action::Point(id, Some(1)));
    assert!(
        matches!(line(&app), Foot::Sends(..)),
        "a point under the pointer still reads"
    );
}
