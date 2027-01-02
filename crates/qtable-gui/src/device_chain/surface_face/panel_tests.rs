//! The open editor's rail and its one panel: the list of messages as sent now, an entry, a variable
//! (decided 2026-12-23).
use super::cost_tests::forty_entries;
use super::display_tests::voice;
use super::overview::{self, Row};
use super::view::{EDITOR_WIDTH, PANEL_WIDTH, RAIL_WIDTH};
use super::*;
use crate::control_focus::{ControlOwner, View, test_registry::rectangles_in};
use crate::device_chain::typing_tests::Window;
use crate::drafts::ControlId;
use crate::inspector::message_line;
use crate::messages::Message;
use crate::style::detail;
use iced::advanced::widget::{Operation, Tree, operation};
use iced::advanced::{Layout, layout, mouse, renderer};
use iced::{Point, Rectangle, Size, Vector};
use qtable_engine::edit::{NewSurface, PlacedDefinition};

fn act(app: &mut App, action: Action) {
    let message = crate::device_chain::Action::Surface(action);
    let _ = crate::update::update(app, Message::Device(message));
}

/// Ten events and thirty parameters, open, with nothing selected.
fn forty() -> (App, DeviceId) {
    let (mut app, id) = voice();
    let track = app.project().device(id).unwrap().0.id;
    let definition = forty_entries();
    let place = ProjectEdit::PlaceSurfaces {
        surfaces: vec![NewSurface {
            track,
            definition: PlacedDefinition::New(0),
            path: Default::default(),
            at: None,
        }],
        definitions: vec![definition],
    };
    run(&mut app, place).unwrap();
    let id = (app.project().track(track).unwrap().devices.last().unwrap()).id;
    if !app.project().device(id).unwrap().1.expanded {
        crate::device_chain::press_fold(&mut app, id);
    }
    clear_entry(&mut app, id);
    (app, id)
}

/// The list's lines as they read: a heading, or an entry's name and its message.
fn lines(app: &App, id: DeviceId, variable: Option<&str>) -> Vec<String> {
    let (track, found) = surface(app, id).unwrap();
    let variable = variable.map(|name| {
        let mut all = found.variables().iter();
        all.find(|v| v.name == name).unwrap()
    });
    let rows = overview::rows(found, variable).into_iter();
    rows.map(|row| match row {
        Row::Heading(heading) => format!("[{heading}]"),
        Row::Entry(key) => {
            let line = overview::line(app, track.id, found, &key).unwrap();
            let pieces = message_line::boxed_line(app.theme, &line).pieces(2000.0);
            let message: String = pieces.into_iter().map(|piece| piece.text).collect();
            let name = overview::name(&entry(found, &key).unwrap()).to_owned();
            format!("{name}: {message}")
        }
    })
    .collect()
}

/// `voice` with a second entry, `/stop`, sent absolutely and with no argument, and nothing selected.
fn two() -> (App, DeviceId) {
    let (mut app, id) = voice();
    act(&mut app, Action::Add(id, false));
    let path = DraftKey::Surface(id, SurfaceField::EntryPath);
    act(&mut app, Action::Draft(path, "/stop".into()));
    act(&mut app, Action::Submit(path));
    act(&mut app, Action::ToggleAbsolute(id));
    clear_entry(&mut app, id);
    (app, id)
}

#[test]
fn the_list_holds_every_message_as_sent_and_follows_a_target_path_being_typed() {
    let (mut app, id) = two();
    let before = lines(&app, id, None);
    assert_eq!(before.len(), 2);
    assert!(
        before[0].starts_with("/play: /choir/voice/0/play"),
        "{before:?}"
    );
    assert!(before[1].starts_with("/stop: /stop"), "{before:?}");
    // The rail's field is narrow, so each line shows the whole path as it is typed.
    let path = DraftKey::Surface(id, SurfaceField::Path);
    let typed = "/a/rather/long/path/for/{box}/of/many";
    act(&mut app, Action::Draft(path, typed.into()));
    let now = lines(&app, id, None);
    let expected = before[0].replace("/voice/0", "/a/rather/long/path/for/0/of/many");
    assert_eq!(now, [expected, before[1].clone()]);
    crate::field_focus::cancel(&mut app);
    assert_eq!(lines(&app, id, None), before);
}

#[test]
fn a_variable_lists_only_the_messages_it_fills_under_its_name_as_typed() {
    let (mut app, id) = two();
    let filled = lines(&app, id, Some("box"));
    assert_eq!(filled.len(), 1, "/stop is absolute: {filled:?}");
    assert!(filled[0].starts_with("/play: "));
    // An argument that takes the variable names it, by the name being typed.
    let entry = surface_keys(&app, id)[1].clone();
    let add = DefinitionEdit::AddField {
        entry: entry.clone(),
        value_type: FieldType::Float,
    };
    run_definition(&mut app, id, add).unwrap();
    let found = surface(&app, id).unwrap().1.events()[1].fields[0]
        .key
        .clone();
    let edit = DefinitionEdit::SetFieldVariable {
        entry,
        field: found,
        variable: qtable_engine::edit::FieldVariable::Named("box".into()),
    };
    run_definition(&mut app, id, edit).unwrap();
    assert_eq!(lines(&app, id, Some("box")).len(), 2);
    let variable = surface(&app, id).unwrap().1.variables()[0].key.clone();
    act(&mut app, Action::SelectVariable(id, variable));
    let name = DraftKey::Surface(id, SurfaceField::VariableName);
    act(&mut app, Action::Draft(name, "crate".into()));
    let typed = lines(&app, id, Some("box"));
    assert!(typed[1].contains("crate"), "{typed:?}");
}

#[test]
fn over_twelve_messages_take_headings() {
    let (app, id) = forty();
    let all = lines(&app, id, None);
    let headings = all.iter().filter(|line| line.starts_with('['));
    assert!(headings.count() >= 2, "{all:?}");
    assert_eq!(all.iter().filter(|line| !line.starts_with('[')).count(), 40);
    let (app, id) = two();
    assert!(lines(&app, id, None).iter().all(|l| !l.starts_with('[')));
}

/// Draws the open device and says how many lines of the list were composed for it.
fn composed(app: &App, id: DeviceId, tree: &mut Tree) -> usize {
    let device = app.project().device(id).unwrap().1;
    let height = detail::DEVICE_TITLE_HEIGHT + detail::DEVICE_BODY_HEIGHT;
    let width = super::super::face::width(device, &app.project().definitions);
    let size = Size::new(width, height);
    let mut widget = super::super::frame::device(app, device, View::Track);
    tree.diff(&widget);
    let mut renderer = crate::grid::test_renderer();
    let limits = layout::Limits::new(Size::ZERO, size);
    let node = widget.as_widget_mut().layout(tree, &renderer, &limits);
    widget.as_widget().draw(
        tree,
        &mut renderer,
        &iced::Theme::Dark,
        &renderer::Style::default(),
        Layout::new(&node),
        mouse::Cursor::Unavailable,
        &Rectangle::with_size(size),
    );
    overview::composed(tree).expect("the list is drawn")
}

#[test]
fn a_long_list_composes_only_the_lines_in_view() {
    let (app, id) = forty();
    let count = composed(&app, id, &mut Tree::empty());
    // The panel is 153 px high inside, and a line 17.
    assert!((6..=9).contains(&count), "{count} of 40 lines composed");
}

/// The words `wanted` where they stand on the open device.
fn placed(app: &App, id: DeviceId, wanted: &'static str) -> Option<Rectangle> {
    struct Find(&'static str, Option<Rectangle>);
    impl Operation for Find {
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
            operate(self);
        }
        fn text(&mut self, _: Option<&iced::widget::Id>, bounds: Rectangle, text: &str) {
            if text == self.0 {
                self.1 = Some(bounds);
            }
        }
    }
    let device = app.project().device(id).unwrap().1;
    let mut widget = super::super::frame::device(app, device, View::Track);
    let renderer = crate::grid::test_renderer();
    let mut tree = Tree::new(&widget);
    let limits = layout::Limits::new(Size::ZERO, Size::new(2000.0, 900.0));
    let node = widget.as_widget_mut().layout(&mut tree, &renderer, &limits);
    let mut find = Find(wanted, None);
    let layout = Layout::new(&node);
    (widget.as_widget_mut()).operate(&mut tree, layout, &renderer, &mut find);
    find.1
}

#[test]
fn the_lists_heading_says_at_its_right_what_a_click_does_while_nothing_is_selected() {
    let (mut app, id) = two();
    let sent = placed(&app, id, overview::SENT_NOW).unwrap();
    let hint = placed(&app, id, overview::HINT).unwrap();
    assert_eq!(hint.center_y(), sent.center_y());
    assert!(hint.x > sent.x + sent.width);
    let end = EDITOR_WIDTH - f32::from(detail::PANEL_INSET);
    assert!((hint.x + hint.width - end).abs() < 1.5, "{hint:?}");
    let first = surface_keys(&app, id)[0].clone();
    select_entry(&mut app, id, first);
    assert_eq!(placed(&app, id, overview::HINT), None);
    // Short of room it goes, and the heading stays.
    assert!(overview::hint_fits(super::panel::INNER_WIDTH));
    assert!(!overview::hint_fits(sent.width + hint.width + 100.0));
}

#[test]
fn a_click_on_a_line_selects_its_entry() {
    let (app, id) = two();
    let mut window = Window::new(app).sized(Size::new(2000.0, 900.0));
    let path = ControlId::field(View::Track, DraftKey::Surface(id, SurfaceField::Path));
    let rail = window.bounds(path);
    let left = rail.x + RAIL_WIDTH + 1.0;
    // The heading over the list stands where the rail's first label does.
    let top = rail.y - detail::LABEL_GAP - 14.0 + detail::DEVICE_HEADING;
    let second = top + 1.5 * overview::PITCH;
    window.click(Point::new(left + 150.0, second));
    let keys = surface_keys(&window.app, id);
    assert_eq!(selected(&window.app, id), Some(keys[1].clone()));
}

#[test]
fn send_mode_stands_in_the_first_row_of_a_parameter_alone() {
    let (mut app, id) = voice();
    let place = |app: &App, control| {
        let device = app.project().device(id).unwrap().1;
        let mut widget = super::super::frame::device(app, device, View::Track);
        let found = rectangles_in(&mut widget, Size::new(2000.0, 900.0));
        found.into_iter().find(|(c, _)| *c == control).map(|c| c.1)
    };
    let mode = ControlId::action(View::Track, "target-send", ControlOwner::Device(id));
    let name = ControlId::field(View::Track, DraftKey::Surface(id, SurfaceField::Name));
    assert_eq!(place(&app, mode), None, "an event sends when it is fired");
    act(&mut app, Action::Add(id, true));
    let (mode, name) = (place(&app, mode).unwrap(), place(&app, name).unwrap());
    assert_eq!(mode.center_y(), name.center_y());
    assert!(mode.x > name.x + name.width);
}

/// Off keeps the address and dims all of it, on the display, in the list and on the line at the foot,
/// which then doesn't say `sends`. What the parameter holds stays bright.
#[test]
fn a_parameter_on_off_keeps_its_address_and_dims_it() {
    use crate::control::path_field::Ownership;
    use crate::control::path_readout::Sends;
    use qtable_engine::model::SendMode;
    let (mut app, id) = voice();
    act(&mut app, Action::Add(id, true));
    let key = selected(&app, id).unwrap();
    let touched = crate::device_chain::foot_line::Touched::Entry(key.clone());
    crate::device_chain::foot_line::touch(&mut app, id, touched);
    let inks = |app: &App| {
        let on_display = super::display::shown(app, id).unwrap().pieces;
        let on_display: Vec<_> = on_display.iter().filter_map(|p| p.ownership).collect();
        let (track, view) = surface(app, id).unwrap();
        let listed = overview::line(app, track.id, view, &key).unwrap();
        let (foot, boxed) = super::message::line(app, id).unwrap();
        assert_eq!(listed.addresses()[0].address, foot.addresses()[0].address);
        let on = |line: &crate::inspector::message_line::Line| -> Vec<_> {
            line.segments().iter().map(|s| s.ownership).collect()
        };
        assert!(
            listed
                .arguments
                .iter()
                .all(|a| { a.ink == crate::inspector::message_line::ArgumentInk::Text })
        );
        let address = foot.addresses()[0].address.clone();
        (address, [on_display, on(&listed), on(&foot)], boxed.sends)
    };
    let set = |app: &mut App, mode| {
        let edit = DefinitionEdit::SetParameterSendMode {
            key: key.clone(),
            mode,
        };
        act(app, Action::Definition(id, edit));
    };
    let (address, sent, leads) = inks(&app);
    assert!(
        sent.iter().all(|inks| inks.contains(&Ownership::Own)),
        "{sent:?}"
    );
    assert_eq!(leads, Sends::Always);
    set(&mut app, SendMode::Off);
    let (kept, off, leads) = inks(&app);
    assert_eq!(kept, address);
    for inks in off {
        assert!(
            !inks.is_empty() && inks.iter().all(|i| *i == Ownership::Inherited),
            "{inks:?}"
        );
    }
    assert_eq!(leads, Sends::Never);
    set(&mut app, SendMode::Continuous);
    assert_eq!(inks(&app).1, sent);
}

#[test]
fn the_open_device_is_as_wide_as_the_rail_the_panel_and_the_face() {
    let (mut app, id) = super::message_tests::track_preset();
    let width = |app: &App| {
        let device = app.project().device(id).unwrap().1;
        super::super::face::width(device, &app.project().definitions)
    };
    let folded = width(&app);
    crate::device_chain::press_fold(&mut app, id);
    assert_eq!((RAIL_WIDTH, PANEL_WIDTH), (126.0, 520.0));
    assert_eq!(width(&app), folded + EDITOR_WIDTH + 1.0);
    assert_eq!(EDITOR_WIDTH + 1.0, 648.0);
}

/// The rail's field is narrow: while nobody types in it, two long paths that differ in their last
/// letters read differently.
#[test]
fn an_idle_rail_shows_the_end_of_a_long_target_path() {
    let (mut app, id) = voice();
    let mut rail = |end: &str| {
        let key = DraftKey::Surface(id, SurfaceField::Path);
        let path = format!("/a/rather/long/target/path/for/{end}");
        act(&mut app, Action::Draft(key, path));
        act(&mut app, Action::Submit(key));
        let (size, pixels) = super::message_tests::drawn(&app, id);
        let row = size.width as usize * 4;
        let rail = RAIL_WIDTH as usize * 2 * 4;
        (pixels.chunks(row).flat_map(|r| r[..rail].to_vec())).collect::<Vec<u8>>()
    };
    assert!(rail("one") != rail("two"));
}

/// Only the rail does that: an entry's own path too long for its field keeps showing its start, as
/// every other path field does.
#[test]
fn an_idle_entry_path_too_long_for_its_field_keeps_its_start() {
    let (mut app, id) = voice();
    let field = DraftKey::Surface(id, SurfaceField::EntryPath);
    act(&mut app, Action::SelectPart(id, display::Part::Own));
    let mut drawn = |end: &str| {
        let path = format!("{}/{end}", "/a/rather/long/entry/path".repeat(6));
        act(&mut app, Action::Draft(field, path));
        act(&mut app, Action::Submit(field));
        let device = app.project().device(id).unwrap().1;
        let mut widget = super::super::frame::device(&app, device, View::Track);
        let all = rectangles_in(&mut widget, Size::new(2000.0, 900.0));
        let wanted = ControlId::field(View::Track, field);
        let at = all.into_iter().find(|(c, _)| *c == wanted).unwrap().1;
        let (size, pixels) = super::message_tests::drawn(&app, id);
        let span = |from: f32, length: f32| from as usize * 2..(from + length) as usize * 2;
        let (rows, columns) = (span(at.y, at.height), span(at.x, at.width));
        let row = size.width as usize * 4;
        (pixels.chunks(row).take(rows.end).skip(rows.start))
            .flat_map(|r| r[columns.start * 4..columns.end * 4].to_vec())
            .collect::<Vec<u8>>()
    };
    let one = drawn("one");
    assert!(
        one.iter().any(|p| *p != one[0]),
        "the field is in the picture"
    );
    assert!(one == drawn("two"), "the start of both is the same");
}

/// Where the shown chain has scrolled to, and how wide its view is.
fn chain(window: &mut Window) -> (f32, f32) {
    #[derive(Default)]
    struct Chain(Option<(f32, f32)>);
    impl Operation for Chain {
        fn traverse(&mut self, children: &mut dyn FnMut(&mut dyn Operation)) {
            children(self);
        }
        fn scrollable(
            &mut self,
            id: Option<&iced::widget::Id>,
            bounds: Rectangle,
            _: Rectangle,
            translation: Vector,
            _: &mut dyn operation::Scrollable,
        ) {
            if id == Some(&iced::widget::Id::new(crate::device_chain::SCROLL)) {
                self.0 = Some((translation.x, bounds.width));
            }
        }
    }
    let mut found = Chain::default();
    window.operate(&mut found);
    found.0.expect("a chain")
}

/// Opening the editor brings the device's left edge to the view's, unless the open device shows whole;
/// closing it moves nothing while any of the device shows.
#[test]
fn opening_the_editor_brings_the_device_to_the_left_edge() {
    let (mut app, id) = forty();
    let track = app.project().device(id).unwrap().0.id;
    let first = app.project().track(track).unwrap().devices[0].id;
    crate::device_chain::press_fold(&mut app, id);
    crate::device_chain::press_fold(&mut app, first);
    let definitions = &app.project().definitions;
    let before = app.project().device(first).unwrap().1;
    let left = super::super::face::width(before, definitions) + detail::CHAIN_GAP;
    let fold = |window: &mut Window| {
        let message = crate::device_chain::Action::Fold(id);
        window.task(iced::Task::done(Message::Device(message)));
    };
    let mut window = Window::new(app).sized(Size::new(1400.0, 900.0));
    assert_eq!(chain(&mut window).0, 0.0);
    fold(&mut window);
    assert_eq!(chain(&mut window).0, left);
    // Closed again it still shows, so the chain stays, as far as it still can.
    fold(&mut window);
    assert!(chain(&mut window).0 <= left);
    // A device that shows whole once open leaves the chain where it is.
    let (app, id) = two();
    let mut window = Window::new(app).sized(Size::new(3000.0, 900.0));
    let fold = |window: &mut Window| {
        let message = crate::device_chain::Action::Fold(id);
        window.task(iced::Task::done(Message::Device(message)));
    };
    fold(&mut window);
    fold(&mut window);
    assert_eq!(chain(&mut window).0, 0.0);
}
