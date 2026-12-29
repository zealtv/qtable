//! Tests of the Remap's face, driven as a hand drives it: what a choice, typing, a drag and a menu do to the
//! device, and what the face reads out.
use super::readout::{Foot, foot};
use super::*;
use crate::control_focus::View;
use crate::device_chain::typing_tests::{Window, device};
use crate::drafts::ControlId;
use iced::keyboard::{Key, key::Named};
use iced::{Event, Point, mouse};
use qtable_engine::edit::PickedNumber;
use qtable_engine::model::NewDevice;
use qtable_engine::scheduler::{AutomationState, AutomationValue};
use qtable_engine::source::Source;
use std::time::{Duration, Instant};

struct Remapped {
    window: Window,
    id: DeviceId,
    /// Each message passes later than the last.
    at: Instant,
}

/// An open Remap that acts on `/pad/xy`, with a row for X and Y from 0 to 1.
fn pad() -> Remapped {
    let mut pad = new();
    let number = |argument, name: &str| PickedNumber {
        argument,
        name: name.into(),
        range: Some([0.0, 1.0]),
        came: None,
    };
    pad.edit(RemapEdit::Pick {
        messages: "/pad/xy".into(),
        numbers: vec![number(1, "X"), number(2, "Y")],
    });
    pad
}

fn new() -> Remapped {
    let (mut app, id) = device(NewDevice::Remap);
    let open = ProjectEdit::SetDeviceExpanded {
        device: id,
        expanded: true,
    };
    app.engine.execute(Command::Edit(open)).unwrap();
    let size = iced::Size::new(1900.0, 900.0);
    Remapped {
        window: Window::new(app).sized(size),
        id,
        at: Instant::now(),
    }
}

const OUT_END: RemapBox = RemapBox::Moved(RemapNumber::OutEnd);
const OUT_START: RemapBox = RemapBox::Moved(RemapNumber::OutStart);

impl Remapped {
    fn edit(&mut self, change: RemapEdit) {
        let change = edit(change, self.id);
        self.window.app.engine.execute(change).unwrap();
    }

    fn act(&mut self, action: Action) {
        let _ = crate::update::update(&mut self.window.app, msg(action));
    }

    fn remap(&self) -> RemapDevice {
        remap_of(self.window.app.project(), self.id)
            .unwrap()
            .1
            .clone()
    }

    fn row(&self, argument: u8) -> RemapRow {
        self.remap().row(argument).unwrap().clone()
    }

    fn key(&self, field: RemapField) -> DraftKey {
        DraftKey::Remap(self.id, field)
    }

    fn at(&self, field: RemapField) -> Point {
        let id = ControlId::field(View::Track, self.key(field));
        self.window.bounds(id).center()
    }

    /// Click into a field, replace its text and press Return.
    fn type_in(&mut self, field: RemapField, text: &str) {
        self.window.rest();
        let at = self.at(field);
        self.window.click(at);
        let draft = msg(Action::Draft(self.key(field), text.into()));
        let _ = crate::update::update(&mut self.window.app, draft);
        self.window.key(Key::Named(Named::Enter));
    }

    fn drag(&mut self, field: RemapField, rises: &[f32]) {
        self.window.rest();
        let start = self.at(field);
        let moved = |y: f32| mouse::Event::CursorMoved {
            position: Point::new(start.x, start.y - y),
        };
        self.window.cursor = start;
        self.window.event(Event::Mouse(moved(0.0)));
        let press = mouse::Event::ButtonPressed(mouse::Button::Left);
        self.window.event(Event::Mouse(press));
        for rise in rises {
            self.window.cursor = Point::new(start.x, start.y - rise);
            self.window.event(Event::Mouse(moved(*rise)));
        }
        let release = mouse::Event::ButtonReleased(mouse::Button::Left);
        self.window.event(Event::Mouse(release));
    }

    fn pass(&mut self, address: &str, args: &[OscType]) {
        self.at += Duration::from_millis(5);
        let (track, _) = self.window.app.project().device(self.id).unwrap();
        let passed = Passing {
            address: address.into(),
            args: args.to_vec(),
            at: self.at,
            source: Source::Output(track.id),
        };
        let feed = self.window.app.device_chain.remap.feeds.get(&self.id);
        let mut passing = feed.map_or_else(Vec::new, |feed| feed.passing.clone());
        passing.retain(|p| p.address != passed.address);
        passing.insert(0, passed);
        pass(&mut self.window.app, self.id, passing);
    }

    /// What the foot reads.
    fn foot(&self) -> String {
        let app = &self.window.app;
        let (track, device) = app.project().device(self.id).unwrap();
        let last = app.device_chain.remap.last(self.id);
        match foot(app, device, &self.remap(), track.id, last) {
            Foot::Says(says) => says.to_owned(),
            Foot::Sends(..) => {
                let settings = self.remap();
                let first = super::readout::first_out(&settings, &last.unwrap().left);
                let args: Vec<_> = first.arguments.iter().map(|(_, a)| (*a).clone()).collect();
                let args = crate::device_chain::monitor_face::args_text(&args);
                let more = match first.more {
                    0 => String::new(),
                    more => format!(" +{more}"),
                };
                format!("sends {} {args}{more}", first.address)
            }
        }
    }

    fn lane(&mut self, argument: u8, number: RemapNumber, value: f64) {
        let (track, _) = remap_of(self.window.app.project(), self.id).unwrap();
        let field = reference(track, self.id, &self.row(argument), number);
        self.window.app.snapshot.automation = vec![AutomationValue {
            field,
            value,
            state: AutomationState::Following,
            clip: None,
        }]
        .into_iter()
        .collect();
    }
}

fn floats(values: &[f32]) -> Vec<OscType> {
    values.iter().map(|value| OscType::Float(*value)).collect()
}

#[test]
fn choosing_an_address_from_the_list_makes_a_row_for_each_of_its_numbers() {
    let mut remap = new();
    let text = OscType::String("go".into());
    remap.pass("/cue", &[OscType::Int(3), text, OscType::Float(0.5)]);
    let choose = msg(Action::Choose(remap.id, "/cue".into()));
    let _ = crate::update::update(&mut remap.window.app, choose);
    let rows = remap.remap().rows;
    assert_eq!(remap.remap().messages, "/cue");
    assert_eq!(
        rows.iter().map(|row| row.argument).collect::<Vec<_>>(),
        [1, 3]
    );
}

#[test]
fn a_typed_path_makes_rows_once_and_keeps_them_after() {
    let mut remap = new();
    remap.pass("/pad/xy", &floats(&[0.5, 0.5]));
    // Not by the keyboard: the window's tick would read the engine, which nothing has passed.
    let key = remap.key(RemapField::Messages);
    let app = &mut remap.window.app;
    update(app, Action::Draft(key, "pad".into()));
    update(app, Action::Submit(key));
    assert_eq!(remap.remap().messages, "/pad");
    assert_eq!(remap.remap().rows.len(), 2);
    remap.type_in(RemapField::Number(1, OUT_END), "10");
    let rows = remap.remap().rows;
    remap.type_in(RemapField::Messages, "/pad/xy");
    assert_eq!(remap.remap().messages, "/pad/xy");
    assert_eq!(remap.remap().rows, rows);
}

#[test]
fn typing_an_out_bound_sets_how_far_it_goes_and_a_drag_stays_within_that() {
    let mut pad = pad();
    pad.type_in(RemapField::Number(1, OUT_END), "1920");
    assert_eq!(pad.row(1).output, [0.0, 1920.0]);
    pad.drag(RemapField::Number(1, OUT_END), &[-10.0, -20.0, -30.0]);
    let row = pad.row(1);
    assert!(row.output[1] < 1920.0, "{row:?}");
    assert_eq!(row.out_span(), [0.0, 1920.0], "the drag keeps the span");
    pad.drag(RemapField::Number(1, OUT_END), &[400.0, 900.0, 3000.0]);
    assert_eq!(pad.row(1).output[1], 1920.0, "no farther than typed");
}

#[test]
fn a_drag_is_one_undo_step() {
    let mut pad = pad();
    pad.type_in(RemapField::Number(1, OUT_END), "1920");
    pad.drag(
        RemapField::Number(1, OUT_END),
        &[-10.0, -20.0, -30.0, -40.0],
    );
    assert!(pad.row(1).output[1] < 1920.0);
    pad.window.undo();
    assert_eq!(pad.row(1).output, [0.0, 1920.0]);
    pad.window.undo();
    assert_eq!(pad.row(1).output, [0.0, 1.0]);
}

#[test]
fn typing_one_bound_leaves_the_other_as_typed() {
    let mut pad = pad();
    pad.type_in(RemapField::Number(2, OUT_START), "1080");
    pad.type_in(RemapField::Number(2, OUT_END), "0");
    assert_eq!(pad.row(2).output, [1080.0, 0.0]);
    assert_eq!(pad.row(2).out_span(), [0.0, 1080.0]);
}

#[test]
fn typing_a_bound_that_a_lane_drives_takes_it_from_the_lane() {
    let mut pad = pad();
    pad.type_in(RemapField::Number(1, OUT_END), "100");
    pad.lane(1, RemapNumber::OutEnd, 40.0);
    let shown = |pad: &Remapped| {
        let (track, _) = remap_of(pad.window.app.project(), pad.id).unwrap();
        shown(
            &pad.window.app,
            track,
            pad.id,
            &pad.row(1),
            RemapNumber::OutEnd,
        )
    };
    assert_eq!(shown(&pad), 40.0);
    pad.type_in(RemapField::Number(1, OUT_END), "50");
    assert_eq!(pad.row(1).output, [0.0, 50.0]);
    assert_eq!(pad.row(1).out_span(), [0.0, 50.0]);
}

#[test]
fn refused_text_stays_for_correction_and_changes_nothing() {
    let mut pad = pad();
    let before = pad.remap();
    let field = RemapField::Number(1, RemapBox::InEnd);
    let key = pad.key(field);
    let app = &mut pad.window.app;
    let _ = crate::update::update(app, msg(Action::Draft(key, "far".into())));
    let _ = crate::update::update(app, msg(Action::Submit(key)));
    assert!(app.drafts.errors.contains_key(&key));
    assert_eq!(pad.remap(), before);
}

#[test]
fn an_unnamed_rows_number_is_typed_and_its_draft_goes_with_the_row() {
    let mut remap = new();
    remap.act(Action::Add(remap.id));
    remap.type_in(RemapField::Number(1, RemapBox::Argument), "4");
    assert_eq!(remap.remap().rows[0].argument, 4);
    let key = remap.key(RemapField::Number(4, RemapBox::InEnd));
    let app = &mut remap.window.app;
    app.drafts.values.insert(key, "7".into());
    let _ = crate::update::update(app, msg(Action::Remove(remap.id, 4)));
    let app = &mut remap.window.app;
    reconcile(app);
    assert!(!app.drafts.values.contains_key(&key));
    assert!(remap.remap().rows.is_empty());
}

#[test]
fn a_right_click_on_a_row_offers_to_delete_it() {
    let mut pad = pad();
    let at = pad.at(RemapField::Number(2, RemapBox::InStart));
    // Left of the row's first box stands its name.
    let name = Point::new(at.x - 60.0, at.y);
    pad.window.click_with(name, mouse::Button::Right);
    let menu = menu_rows(&pad.window.app, pad.id, 2);
    assert_eq!(menu.len(), 1);
    assert!(pad.window.app.overlay.is_some(), "the menu is open");
    let _ = crate::update::update(&mut pad.window.app, msg(Action::Remove(pad.id, 2)));
    assert_eq!(pad.remap().rows.len(), 1);
    assert_eq!(pad.remap().rows[0].name, "X");
    assert!(menu_rows(&pad.window.app, pad.id, 2).is_empty());
}

#[test]
fn the_foot_says_the_last_message_as_it_left() {
    let mut pad = pad();
    assert_eq!(pad.foot(), "Nothing it picks has passed yet");
    for (argument, typed) in [(1, [0.0, 1920.0]), (2, [1080.0, 0.0])] {
        let mut row = pad.row(argument);
        row.type_output(typed);
        row.as_type = RemapType::Int;
        pad.edit(RemapEdit::SetRow { argument, row });
    }
    pad.pass("/pad/xy", &floats(&[0.42, 0.71]));
    pad.pass("/other", &floats(&[0.9]));
    assert_eq!(pad.foot(), "sends /pad/xy 806 313");
}

#[test]
fn a_lane_that_moves_a_bound_says_nothing_until_the_next_message() {
    let mut pad = pad();
    pad.type_in(RemapField::Number(1, OUT_END), "100");
    pad.pass("/pad/xy", &floats(&[0.5, 0.0]));
    let left = |pad: &Remapped| {
        let last = pad.window.app.device_chain.remap.last(pad.id).unwrap();
        last.left.args[0].clone()
    };
    assert_eq!(left(&pad), OscType::Float(50.0));
    pad.lane(1, RemapNumber::OutEnd, 40.0);
    pad.pass("/other", &floats(&[0.9]));
    assert_eq!(left(&pad), OscType::Float(50.0));
    pad.pass("/pad/xy", &floats(&[0.5, 0.0]));
    assert_eq!(left(&pad), OscType::Float(20.0));
    // A setting typed since shows at once.
    pad.window.app.snapshot.automation = Default::default();
    let mut row = pad.row(1);
    row.type_output([0.0, 10.0]);
    pad.edit(RemapEdit::SetRow { argument: 1, row });
    pad.pass("/other", &floats(&[0.9]));
    assert_eq!(left(&pad), OscType::Float(5.0));
}

#[test]
fn the_bar_stands_where_the_number_came_in() {
    let mut row = pad().row(1);
    row.input = [10.0, 0.0];
    let place = |value| super::readout::place(&row, Some(&OscType::Float(value)));
    assert_eq!(place(7.5), Some(0.25));
    assert_eq!(place(12.0), Some(0.0));
    assert_eq!(place(-3.0), Some(1.0));
    assert_eq!(super::readout::place(&row, None), None);
    assert_eq!(
        super::readout::place(&row, Some(&OscType::Bool(true))),
        None
    );
}

#[test]
fn six_rows_fit_and_the_boxes_stand_level_with_the_face() {
    assert!(6.0 * super::view::pitch(6) - 1.0 <= 126.0);
    assert!(5.0 * super::view::pitch(5) <= 126.0);
    let closed = super::view::FACE;
    let mut remap = new();
    let width_of = |remap: &Remapped| {
        let (_, device) = remap.window.app.project().device(remap.id).unwrap();
        super::width(device)
    };
    assert_eq!(width_of(&remap), closed + super::view::EDITOR);
    let shut = ProjectEdit::SetDeviceExpanded {
        device: remap.id,
        expanded: false,
    };
    remap
        .window
        .app
        .engine
        .execute(Command::Edit(shut))
        .unwrap();
    assert_eq!(width_of(&remap), closed);
}

#[test]
fn the_info_view_says_how_far_a_lane_moves_an_out_bound() {
    let mut pad = pad();
    pad.type_in(RemapField::Number(1, OUT_END), "1920");
    let project = pad.window.app.project();
    let (track, _) = remap_of(project, pad.id).unwrap();
    let row = pad.row(1);
    let line = |number| span_line(project, &reference(track, pad.id, &row, number));
    let says = "A knob or a lane moves it from 0.00 to 1920.00.";
    assert_eq!(line(RemapNumber::OutEnd).as_deref(), Some(says));
    assert_eq!(line(RemapNumber::OutStart).as_deref(), Some(says));
    assert_eq!(line(RemapNumber::Curve), None);
}

/// A device before this one may have scaled the number: the range its source declares is then not the one it
/// comes in.
#[test]
fn a_declared_range_fills_in_only_where_the_number_lies_in_it() {
    let example = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/xy-colour-span.qtable"
    );
    let project = qtable_engine::file::load(std::path::Path::new(example)).unwrap();
    let track = &project.tracks[0];
    let surfaces = track.surfaces(&project.definitions);
    let pad = surfaces.into_iter().next().unwrap();
    let source = Source::Parameter {
        track: track.id,
        device: DeviceRef::Chain(pad.id()),
        key: qtable_engine::source::KeyId::of("spring"),
    };
    let passed = Passing {
        address: "/pad/spring".into(),
        args: floats(&[-0.5, 64.0]),
        at: Instant::now(),
        source,
    };
    let numbers = source::numbers(&project, &passed);
    let said: Vec<_> = numbers.iter().map(|n| (&*n.name, n.range)).collect();
    assert_eq!(said, [("x", Some([-1.0, 1.0])), ("y", None)]);
}

/// `/0` sent to `/{t}`, with no row.
fn sent_as_t() -> Remapped {
    let mut remap = new();
    remap.type_in(RemapField::SendAs, "{t}");
    remap.type_in(RemapField::Messages, "/0");
    remap
}

/// The control of Send As's variable on the face.
fn variable_control(remap: &Remapped) -> ControlId {
    let field = crate::drafts::SurfaceField::Variable(0);
    ControlId::field(View::Track, DraftKey::Surface(remap.id, field))
}

fn current(remap: &Remapped) -> String {
    let variable = remap.remap().variable.unwrap();
    variable.current().text().into_owned()
}

#[test]
fn a_typed_send_as_with_a_variable_puts_its_module_on_the_face() {
    let mut remap = new();
    let width = |remap: &Remapped| {
        let (_, device) = remap.window.app.project().device(remap.id).unwrap();
        width(device)
    };
    let without = width(&remap);
    remap.type_in(RemapField::SendAs, "{t}/layer/");
    assert_eq!(remap.remap().send_as, "/{t}/layer");
    assert!(width(&remap) > without);
    let number = remap.window.bounds(variable_control(&remap));
    assert!(number.width > 40.0, "{number:?}");
    // Its value lands as one edit from the box, and from the keys beside it.
    remap.window.rest();
    remap.window.click(number.center());
    let typed = [Key::Character("2".into()), Key::Named(Named::Enter)];
    typed.into_iter().for_each(|key| remap.window.key(key));
    assert_eq!(current(&remap), "2");
    remap.window.rest();
    // The `+` stands under the right half of the number.
    let number = remap.window.bounds(variable_control(&remap));
    let up = Point::new(
        number.x + number.width * 0.75,
        number.y + number.height + 20.0,
    );
    remap.window.click(up);
    assert_eq!(current(&remap), "3");
    // Without its braces it goes, and the face is as it was.
    remap.type_in(RemapField::SendAs, "/3");
    assert_eq!(remap.remap().variable, None);
    assert_eq!(width(&remap), without);
}

#[test]
fn typed_values_are_the_ones_the_variable_takes_and_a_bad_text_stays() {
    let mut remap = sent_as_t();
    remap.type_in(RemapField::Values, "strings, brass");
    let values = remap.remap().variable.unwrap().values;
    assert_eq!(values.text(), "strings, brass");
    assert_eq!(current(&remap), "strings");
    for (field, text) in [
        (RemapField::Values, "0..,"),
        (RemapField::SendAs, "/{a}/{b}"),
    ] {
        let before = remap.remap();
        remap.type_in(field, text);
        assert_eq!(remap.remap(), before);
        let key = remap.key(field);
        let drafts = &remap.window.app.drafts;
        assert!(drafts.errors.contains_key(&key), "{text}");
        assert_eq!(drafts.values.get(&key).map(String::as_str), Some(text));
    }
}

#[test]
fn a_remap_that_only_sends_elsewhere_gets_no_rows() {
    let mut remap = sent_as_t();
    assert_eq!(remap.remap().rows, []);
    let choose = msg(Action::Choose(remap.id, "/0/tilt".into()));
    let _ = crate::update::update(&mut remap.window.app, choose);
    assert_eq!(remap.remap().messages, "/0/tilt");
    assert_eq!(remap.remap().rows, []);
}

#[test]
fn the_foot_reads_the_address_it_sends_to() {
    let mut remap = sent_as_t();
    remap.pass("/0/gain", &floats(&[40.0]));
    assert_eq!(remap.foot(), "sends /0/gain 40.00");
    // A lane has it on 2 when the next one passes.
    let field = variable_field(&remap);
    let lane = AutomationValue {
        field,
        value: 2.0,
        state: AutomationState::Following,
        clip: None,
    };
    remap.window.app.snapshot.automation = vec![lane].into_iter().collect();
    remap.pass("/0/gain", &floats(&[41.0]));
    assert_eq!(remap.foot(), "sends /2/gain 41.00");
}

/// Send As's variable, as the seam knows it.
fn variable_field(remap: &Remapped) -> FieldRef {
    let (track, held) = remap_of(remap.window.app.project(), remap.id).unwrap();
    FieldRef {
        parameter: ParameterRef {
            track,
            device: DeviceRef::Chain(remap.id),
            key: ParameterKey(TARGET_PATH.into()),
        },
        field: held.variable.as_ref().unwrap().field_key(),
    }
}

#[test]
fn a_clips_lane_and_map_mode_find_the_variable_as_they_do_a_surfaces() {
    let mut remap = sent_as_t();
    let field = variable_field(&remap);
    let track = field.parameter.track;
    let app = &mut remap.window.app;
    let clip = ProjectEdit::CreateClip {
        track,
        slot: 0,
        length: qtable_engine::model::BeatTime(3840),
    };
    app.engine.execute(Command::Edit(clip)).unwrap();
    let entries = crate::inspector::lane_view::chooser::entries::entries(app.project(), track, 0);
    let mut items = entries.iter().flat_map(|device| &device.items);
    let item = items.find(|item| {
        item.target.parameter == field.parameter.key && item.target.field == field.field
    });
    assert_eq!(item.map(|item| item.label.as_str()), Some("t"));
    let (_, device) = app.project().device(remap.id).unwrap();
    let mut widget = crate::device_chain::frame::device(app, device, View::Track);
    let size = iced::Size::new(2000.0, 400.0);
    let declared = crate::control_focus::test_registry::declared(&mut widget, size);
    let control = qtable_engine::model::ControlRef::Argument(field);
    assert!(declared.contains(&control), "{declared:?}");
}

#[test]
fn a_rows_address_is_typed_and_the_foot_says_where_its_number_goes() {
    let mut pad = pad();
    let place = floats(&[0.25, 0.75]);
    pad.type_in(RemapField::Address(1), "x/");
    assert_eq!(pad.row(1).address, "/x");
    pad.pass("/pad/xy", &place);
    assert_eq!(pad.foot(), "sends /pad/xy 0.75 +1");
    pad.type_in(RemapField::Address(2), "/y");
    pad.pass("/pad/xy", &place);
    assert_eq!(pad.foot(), "sends /pad/xy/x 0.25 +1");
    // Each row of the face still reads its own number as it left.
    let last = pad.window.app.device_chain.remap.last(pad.id).unwrap();
    assert_eq!(last.left.args, place);
    // A path that can't be one stays for correction, and an empty one puts the number back.
    let key = pad.key(RemapField::Address(2));
    pad.type_in(RemapField::Address(2), "/a b");
    assert_eq!(pad.row(2).address, "/y");
    assert!(pad.window.app.drafts.errors.contains_key(&key));
    pad.type_in(RemapField::Address(2), "");
    assert_eq!(pad.row(2).address, "");
    // A draft goes with its row.
    let remove = msg(Action::Remove(pad.id, 2));
    let _ = crate::update::update(&mut pad.window.app, remove);
    pad.window.app.drafts.values.insert(key, "/z".into());
    reconcile(&mut pad.window.app);
    assert_eq!(pad.window.app.drafts.values.get(&key), None);
}

/// An open Remap on `/freq`, chosen while 440 passed: nothing says its range.
fn freq() -> Remapped {
    let mut remap = new();
    remap.pass("/freq", &floats(&[440.0]));
    remap.act(Action::Choose(remap.id, "/freq".into()));
    remap
}

#[test]
fn a_chosen_number_nobody_declares_passes_as_it_comes_until_its_row_is_set() {
    let mut remap = freq();
    let row = remap.row(1);
    assert_eq!(
        (row.open, row.input, row.output),
        (true, [0.0, 1000.0], [0.0, 1000.0])
    );
    remap.pass("/freq", &floats(&[12000.0]));
    assert_eq!(remap.foot(), "sends /freq 12000.00");
    // As and Address leave it open.
    remap.act(Action::As(remap.id, 1, RemapType::Int));
    remap.type_in(RemapField::Address(1), "/hz");
    assert!(remap.row(1).open);
    remap.pass("/freq", &floats(&[12000.4]));
    assert_eq!(remap.foot(), "sends /freq/hz 12000");
    remap.type_in(RemapField::Number(1, OUT_END), "1");
    let row = remap.row(1);
    assert_eq!(
        (row.open, row.input, row.output),
        (false, [0.0, 1000.0], [0.0, 1.0])
    );
    remap.window.undo();
    let row = remap.row(1);
    assert_eq!((row.open, row.output), (true, [0.0, 1000.0]), "one step");
}

#[test]
fn every_box_of_an_open_row_sets_it_typed_or_dragged_and_one_undo_opens_it() {
    let boxes = [
        (RemapBox::InStart, "20", 300.0),
        (RemapBox::InEnd, "500", -300.0),
        (OUT_START, "20", 300.0),
        (OUT_END, "500", -300.0),
        (RemapBox::Moved(RemapNumber::Curve), "0.5", 60.0),
        // The number that was shown.
        (OUT_END, "1000", -300.0),
        (RemapBox::Moved(RemapNumber::Curve), "0", 60.0),
    ];
    for (number, text, rise) in boxes {
        let field = RemapField::Number(1, number);
        let mut remap = freq();
        let open = remap.row(1);
        remap.type_in(field, text);
        assert!(!remap.row(1).open, "{number:?} typed {text}");
        remap.window.undo();
        assert_eq!(remap.row(1), open, "{number:?} typed {text}");
        remap.drag(field, &[rise / 3.0, rise / 2.0, rise]);
        assert!(!remap.row(1).open, "{number:?} dragged");
        remap.window.undo();
        assert_eq!(remap.row(1), open, "{number:?} dragged");
    }
    // A double click on a number that stands at its default moves nothing.
    let mut remap = freq();
    remap.act(Action::Reset(remap.id, 1, RemapNumber::Curve));
    assert!(remap.row(1).open);
}

#[test]
fn an_added_row_and_another_argument_begin_with_the_number_that_came() {
    let mut remap = freq();
    remap.pass("/freq", &floats(&[440.0, -3.0, 70.0]));
    remap.act(Action::Add(remap.id));
    let row = remap.row(2);
    assert_eq!((row.open, row.input, &*row.name), (true, [-10.0, 10.0], ""));
    // Not by the keyboard: the window's tick would read the engine, which nothing has passed.
    let key = remap.key(RemapField::Number(2, RemapBox::Argument));
    remap.act(Action::Draft(key, "3".into()));
    remap.act(Action::Submit(key));
    let row = remap.row(3);
    assert_eq!((row.open, row.input), (true, [0.0, 100.0]));
    // A range somebody typed goes with the row.
    remap.type_in(RemapField::Number(3, OUT_END), "7");
    remap.type_in(RemapField::Number(3, RemapBox::Argument), "2");
    let row = remap.row(2);
    assert_eq!(
        (row.open, row.input, row.output),
        (false, [0.0, 100.0], [0.0, 7.0])
    );
}

#[test]
fn the_info_view_says_an_open_row_is_not_set() {
    let mut remap = freq();
    let line = |remap: &Remapped, number| {
        let project = remap.window.app.project();
        let (track, _) = remap_of(project, remap.id).unwrap();
        span_line(project, &reference(track, remap.id, &remap.row(1), number))
    };
    let says =
        "Not set yet: numbers pass as they came. A knob or a lane moves it from 0.00 to 1000.00.";
    assert_eq!(line(&remap, RemapNumber::OutEnd).as_deref(), Some(says));
    assert_eq!(line(&remap, RemapNumber::Curve).as_deref(), Some(OPEN));
    remap.type_in(RemapField::Number(1, OUT_END), "1");
    assert_eq!(line(&remap, RemapNumber::Curve), None);
}

#[test]
fn only_a_remap_with_nothing_chosen_says_what_to_choose() {
    let mut remap = new();
    assert!(unset(&remap.remap()));
    remap = freq();
    remap.act(Action::Remove(remap.id, 1));
    assert!(remap.remap().rows.is_empty() && !unset(&remap.remap()));
}
