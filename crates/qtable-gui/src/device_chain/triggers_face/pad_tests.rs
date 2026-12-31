//! Rows as pads (decided 2026-12-23), in the whole window: what fires a row, and all that must not.
use super::tests::{app, expand};
use super::*;
use crate::control_focus::View;
use crate::device_chain::surface_face::message_tests::{drawn_under, write};
use crate::device_chain::typing_tests::Window;
use crate::drafts::ControlId;
use iced::keyboard::{Key, key::Named};
use iced::{Event, Point, Rectangle, mouse};
use qtable_engine::edit::{MappingEdit, NewTriggerRow};
use qtable_engine::model::{ControlRef, KeyName, KeySource, MidiMessage, MidiSource, Source};
use qtable_test_support::TestReceiver;
use std::time::Duration;

/// Three rows, `/go 1`, Blackout and `/bang`, behind a receiver.
pub(super) struct Rig {
    pub(super) window: Window,
    pub(super) id: DeviceId,
    pub(super) keys: Vec<EntryKey>,
    pub(super) receiver: TestReceiver,
}

pub(super) fn rig(expanded: bool) -> Rig {
    let receiver = TestReceiver::bind().unwrap();
    let (mut app, id, keys) = app(receiver.addr().port());
    expand(&mut app, id, expanded);
    let window = Window::new(app);
    Rig {
        window,
        id,
        keys,
        receiver,
    }
}

impl Rig {
    pub(super) fn pad(&self, index: usize) -> Rectangle {
        let field = key(self.id, TriggersField::Fire(index));
        (self.window).bounds(ControlId::field_action(View::Track, field, "fire"))
    }

    pub(super) fn mouse(&mut self, at: Point, event: mouse::Event) {
        self.window.cursor = at;
        self.window.event(Event::Mouse(event));
    }

    pub(super) fn press(&mut self, at: Point) {
        self.mouse(at, mouse::Event::ButtonPressed(mouse::Button::Left));
    }

    pub(super) fn release(&mut self, at: Point) {
        self.mouse(at, mouse::Event::ButtonReleased(mouse::Button::Left));
    }

    pub(super) fn move_to(&mut self, at: Point) {
        self.mouse(at, mouse::Event::CursorMoved { position: at });
    }

    pub(super) fn enter(&mut self) {
        self.window.key(Key::Named(Named::Enter));
    }

    /// Lets the click that closed a menu be long ago.
    fn wait(&mut self) {
        self.window.app.forget_closed_menu();
    }

    fn names(&self) -> Vec<String> {
        let (_, list, _) = list(&self.window.app, self.id).unwrap();
        list.entries.iter().map(view::row_label).collect()
    }

    /// The addresses sent since the last call. A last hit of its own ends the wait for them, so what
    /// was sent before it has arrived.
    pub(super) fn sent(&mut self) -> Vec<String> {
        let track = list(&self.window.app, self.id).unwrap().0;
        let device = self.id;
        crate::edit_actions::run_edit(
            &mut self.window.app,
            Command::Edit(ProjectEdit::EditTriggers {
                device,
                edit: TriggersEdit::Add {
                    before: None,
                    rows: vec![NewTriggerRow::message("abs /last")],
                },
            }),
        );
        let (_, list, _) = list(&self.window.app, self.id).unwrap();
        let key = list.entries.last().unwrap().key.clone();
        let event = EventRef { device, key };
        let fire = Command::FireEvent { track, event };
        self.window.app.engine.execute(fire).unwrap();
        let mut sent = Vec::new();
        loop {
            let next = self.receiver.wait_for_messages(1, Duration::from_secs(2));
            let addr = next.unwrap().remove(0).1.addr;
            if addr == "/last" {
                break;
            }
            sent.push(addr);
        }
        self.window.app.engine.execute(Command::Undo).unwrap();
        sent
    }
}

const GO: &str = "/out/t/lx/go";
const BLACKOUT: &str = "/lx/blackout";
const BANG: &str = "/out/t/lx/bang";

#[test]
fn closed_all_of_a_row_fires_it_once_a_click() {
    let mut rig = rig(false);
    let pad = rig.pad(0);
    assert_eq!((pad.width, pad.height), (240.0, 38.0), "three rows");
    let y = pad.center_y();
    for x in [pad.x + 1.0, pad.x + 60.0, pad.x + pad.width - 1.0] {
        rig.window.click(Point::new(x, y));
        assert_eq!(rig.sent(), [GO], "at {x}");
    }
    // Two quick clicks are two hits, as on any pad.
    rig.window.click(pad.center());
    rig.window.click(pad.center());
    assert_eq!(rig.sent(), [GO, GO]);
}

#[test]
fn open_only_the_number_fires() {
    let mut rig = rig(true);
    let cap = rig.pad(1);
    assert_eq!((cap.width, cap.height), (22.0, 16.0));
    rig.window.click(cap.center());
    assert_eq!(rig.sent(), [BLACKOUT]);
    let text = Point::new(cap.x + cap.width + 20.0, cap.center_y());
    rig.window.click(text);
    rig.window.click(text);
    assert_eq!(rig.sent(), [""; 0]);
    assert_eq!(selected(&rig.window.app, rig.id), Some(rig.keys[1].clone()));
}

/// A click on the prompt gives the new-row field the keyboard, and the row whose number was clicked before
/// it must not take the field's Return.
#[test]
fn return_in_the_new_row_field_adds_the_row_and_fires_none() {
    let mut rig = rig(true);
    let field = ControlId::field(View::Track, key(rig.id, TriggersField::Message));
    let prompt = rig.window.bounds(field).center();
    let row = rig.pad(0);
    let text = Point::new(row.x + row.width + 20.0, row.center_y());
    let cap = rig.pad(1).center();
    rig.window.click(text);
    rig.window.click(cap);
    assert_eq!(rig.sent(), [BLACKOUT]);
    assert!(rig.window.app.control_focus.current().is_some());
    rig.window.click(prompt);
    assert_eq!(rig.window.app.control_focus.current(), None);
    let count = |rig: &Rig| list(&rig.window.app, rig.id).unwrap().1.entries.len();
    for (typed, rows) in [("/new 1", 4), ("/new 2", 5)] {
        rig.window.type_text(typed);
        rig.enter();
        assert_eq!(count(&rig), rows, "{typed}");
        assert_eq!(rig.sent(), [""; 0], "{typed}");
    }
    // However else a field came by the keyboard, Return is its own.
    rig.window.click(cap);
    assert_eq!(rig.sent(), [BLACKOUT]);
    rig.window.task(typing::focus_new(rig.id));
    assert!(rig.window.app.control_focus.current().is_some());
    rig.window.type_text("/new 3");
    rig.enter();
    assert_eq!((count(&rig), rig.sent()), (6, vec![]));
    // The number takes Return again once it is clicked again.
    rig.window.click(cap);
    rig.enter();
    assert_eq!(rig.sent(), [BLACKOUT, BLACKOUT]);
}

#[test]
fn pointing_scrolling_dragging_and_a_right_click_fire_nothing() {
    for expanded in [false, true] {
        let mut rig = rig(expanded);
        let pads: Vec<_> = (0..3).map(|row| rig.pad(row).center()).collect();
        for &at in &pads {
            rig.move_to(at);
            let delta = mouse::ScrollDelta::Lines { x: 0.0, y: -3.0 };
            rig.mouse(at, mouse::Event::WheelScrolled { delta });
        }
        assert_eq!(rig.sent(), [""; 0], "pointing and the wheel");
        // A press that began on the heading, dragged over the pads and let go there.
        let heading = Point::new(pads[0].x, rig.pad(0).y - 8.0);
        rig.press(heading);
        rig.move_to(pads[1]);
        rig.release(pads[1]);
        assert_eq!(rig.sent(), [""; 0], "a press from elsewhere");
        // One that began on a pad fired that one, and none it goes over.
        rig.press(pads[0]);
        rig.move_to(pads[1]);
        rig.release(pads[2]);
        assert_eq!(rig.sent(), [GO], "a drag");
        rig.window.click_with(pads[1], mouse::Button::Right);
        assert!(rig.window.app.menu_target().is_some());
        assert_eq!(rig.sent(), [""; 0], "a right click");
    }
}

#[test]
fn the_title_bar_and_a_device_that_is_off_fire_nothing() {
    let mut rig = rig(false);
    let pad = rig.pad(0);
    rig.window.click(Point::new(pad.x + 80.0, pad.y - 30.0));
    assert_eq!(rig.window.app.selection.devices, [rig.id], "the title bar");
    assert_eq!(rig.sent(), [""; 0]);
    crate::detail_switch::capture(&mut rig.window.app, "device-off");
    rig.window.click(pad.center());
    let device = rig.window.app.project().device(rig.id).unwrap().1;
    assert!(!crate::device_chain::shown_on(&rig.window.app, device));
    let (_, dark) = brightest(&rig.window.app, rig.id);
    assert!(dark < 228, "a hit that sends nothing doesn't flash: {dark}");
    assert_eq!(rig.sent_while_off(), [""; 0]);
}

impl Rig {
    /// `sent` for a device that is off, whose own rows can't end the wait.
    fn sent_while_off(&mut self) -> Vec<String> {
        let got = self
            .receiver
            .wait_for_messages(1, Duration::from_millis(300));
        got.map_or_else(|_| Vec::new(), |sent| vec![sent[0].1.addr.clone()])
    }
}

/// The least and the most red of the first row's ground, left of its number.
fn brightest(app: &App, id: DeviceId) -> (u8, u8) {
    let (size, pixels) = drawn_under(app, id, mouse::Cursor::Unavailable);
    let y = 2 * (detail::DEVICE_TITLE_HEIGHT + detail::DEVICE_BODY_INSET + 15.0 + 19.0) as usize;
    let row = (10..16).map(|x| pixels[(y * size.width as usize + x) * 4]);
    (row.clone().min().unwrap(), row.max().unwrap())
}

#[test]
fn a_fired_row_flashes_white_all_over() {
    let mut rig = rig(false);
    let (_, idle) = brightest(&rig.window.app, rig.id);
    assert_eq!(idle, 92);
    let (track, event) = {
        let track = list(&rig.window.app, rig.id).unwrap().0;
        let (device, key) = (rig.id, rig.keys[0].clone());
        (track, EventRef { device, key })
    };
    let later = std::time::Instant::now() + Duration::from_secs(60);
    rig.window.app.event_feedback.fired(track, event, later);
    assert_eq!(brightest(&rig.window.app, rig.id), (228, 228));
}

#[test]
fn map_mode_takes_a_rows_number_and_fires_nothing_anywhere_on_it() {
    use crate::map_mode::Action as Map;
    let mut rig = rig(false);
    crate::map_mode::update(&mut rig.window.app, Map::Toggle);
    let pad = rig.pad(1);
    let mut regions = Vec::new();
    {
        let mut found = Regions(&mut regions);
        rig.window.operate(&mut found);
    }
    let (list_at, rows): (Vec<_>, Vec<_>) = regions
        .into_iter()
        .filter(|(_, control)| {
            matches!(
                control,
                ControlRef::Event { .. } | ControlRef::EventList { .. }
            )
        })
        .partition(|(_, control)| matches!(control, ControlRef::EventList { .. }));
    assert_eq!(list_at.len(), 1, "the heading");
    assert_eq!(list_at[0].0.height, device_heading(), "all of it");
    assert_eq!(rows.len(), 3);
    for (region, _) in &rows {
        assert_eq!(region.width, 22.0, "the number, so the name stays readable");
    }
    for x in [pad.x + 5.0, pad.x + 60.0, pad.x + pad.width - 8.0] {
        rig.window.click(Point::new(x, pad.center_y()));
    }
    rig.window.click_with(pad.center(), mouse::Button::Right);
    assert_eq!(rig.window.app.menu_target(), None);
    assert_eq!(rig.sent(), [""; 0]);
}

fn device_heading() -> f32 {
    crate::control::device_layout::HEADING_HEIGHT
}

/// What Map Mode may cover, and where.
struct Regions<'a>(&'a mut Vec<(Rectangle, ControlRef)>);

impl iced::advanced::widget::Operation for Regions<'_> {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn iced::advanced::widget::Operation)) {
        operate(self);
    }
    fn custom(
        &mut self,
        _: Option<&iced::advanced::widget::Id>,
        bounds: Rectangle,
        state: &mut dyn std::any::Any,
    ) {
        use crate::control::help::{Declared, DeclaredRegions};
        if let Some(declared) = state.downcast_ref::<Declared>() {
            self.0.push((bounds, declared.0.clone()));
        } else if let Some(regions) = state.downcast_ref::<DeclaredRegions>() {
            self.0.extend(regions.0.iter().cloned());
        }
    }
}

#[test]
fn return_fires_the_row_clicked_last_and_never_one_that_took_its_place() {
    let mut rig = rig(false);
    let at = rig.pad(1).center();
    rig.window.click(at);
    rig.enter();
    assert_eq!(rig.sent(), [BLACKOUT, BLACKOUT]);
    // The row goes, and the next one moves up into its place.
    rig.window.click(at);
    assert_eq!(rig.sent(), [BLACKOUT]);
    remove(&mut rig.window.app, rig.id, rig.keys[1].clone());
    rig.window
        .event(Event::Window(iced::window::Event::Focused));
    rig.enter();
    assert_eq!(rig.sent(), [""; 0], "the row that moved up");
    // And an undo that puts it back under the one clicked since.
    rig.window.click(at);
    assert_eq!(rig.sent(), [BANG]);
    let command_z = Key::Character("z".into());
    rig.window
        .chord(command_z, iced::keyboard::Modifiers::COMMAND);
    assert_eq!(rig.names(), ["/go 1", "Blackout", "/bang"]);
    rig.enter();
    assert_eq!(rig.sent(), [""; 0], "the row that came back");
}

#[test]
fn return_in_a_rows_menu_or_name_fires_no_pad_clicked_before() {
    for expanded in [false, true] {
        let mut rig = rig(expanded);
        let first = rig.pad(0).center();
        rig.window.click(first);
        assert_eq!(rig.sent(), [GO]);
        rig.window
            .click_with(rig.pad(1).center(), mouse::Button::Right);
        rig.window.key(Key::Named(Named::ArrowDown));
        // Rename, which opens the device and takes the row's name.
        rig.enter();
        let app = &rig.window.app;
        assert!(list(app, rig.id).unwrap().2, "open");
        assert_eq!(selected(app, rig.id), Some(rig.keys[1].clone()));
        rig.window.type_text("Dark");
        rig.enter();
        assert_eq!(rig.names(), ["/go 1", "Dark", "/bang"]);
        assert_eq!(rig.sent(), [""; 0], "open {expanded}");
    }
}

#[test]
fn the_second_press_of_a_double_click_on_a_menu_row_fires_nothing_under_it() {
    let mut rig = rig(false);
    let at = rig.pad(0).center();
    rig.window.click_with(at, mouse::Button::Right);
    // Delete, the second row, which stands over a pad.
    let delete = Point::new(at.x + 30.0, at.y + 32.0);
    rig.window.click(delete);
    assert_eq!(rig.names(), ["Blackout", "/bang"]);
    assert_eq!(rig.window.app.menu_target(), None);
    rig.window.click(delete);
    assert_eq!(rig.sent(), [""; 0]);
    // A click after that is one of its own.
    rig.wait();
    rig.window.click(rig.pad(0).center());
    assert_eq!(rig.sent(), [BLACKOUT]);
}

#[test]
fn a_short_list_fills_the_height_and_a_long_one_scrolls() {
    let heights: Vec<f32> = (0..9).map(view::pad_height).collect();
    assert_eq!(
        heights,
        [38.0, 38.0, 38.0, 38.0, 28.0, 22.0, 18.0, 15.0, 15.0]
    );
    for (rows, height) in heights.into_iter().enumerate().skip(1) {
        let list = rows as f32 * (height + detail::DEVICE_ROW_GAP) - detail::DEVICE_ROW_GAP;
        assert_eq!(
            list <= detail::TRIGGERS_LIST_HEIGHT,
            rows < 8,
            "{rows} rows"
        );
    }
}

/// A list that scrolls keeps its pads clear of the scrollbar, and all of each in sight.
#[test]
fn the_pads_of_a_long_list_stand_clear_of_its_scrollbar() {
    let mut rig = rig(false);
    let rows = (0..20).map(|n| NewTriggerRow::message(format!("/{n}")));
    let add = TriggersEdit::Add {
        before: None,
        rows: rows.collect(),
    };
    let left = rig.pad(0).x;
    run(&mut rig.window.app, rig.id, add, None, "test");
    let pad = rig.pad(0);
    assert_eq!((pad.x, pad.width, pad.height), (left, 228.0, 15.0));
    assert_eq!(rig.pad(1).y - pad.y, 17.0);
    // A press on the scrollbar, and one on the gap between, fires nothing.
    for x in [pad.x + 231.0, pad.x + 238.0] {
        rig.window.click(Point::new(x, pad.center_y()));
    }
    assert_eq!(rig.sent(), [""; 0]);
}

/// Every text on the device, in the order it is laid out.
pub(super) fn words(app: &App, id: DeviceId) -> Vec<String> {
    #[derive(Default)]
    struct Texts(Vec<String>);
    impl iced::advanced::widget::Operation for Texts {
        fn traverse(
            &mut self,
            operate: &mut dyn FnMut(&mut dyn iced::advanced::widget::Operation),
        ) {
            operate(self);
        }
        fn text(&mut self, _: Option<&iced::advanced::widget::Id>, _: Rectangle, text: &str) {
            self.0.push(text.to_owned());
        }
    }
    let device = app.project().device(id).unwrap().1;
    let mut widget = view::view(app, device, View::Track);
    let renderer = crate::grid::test_renderer();
    let mut tree = iced::advanced::widget::Tree::new(&widget);
    let limits =
        iced::advanced::layout::Limits::new(iced::Size::ZERO, iced::Size::new(600.0, 169.0));
    let node = widget.as_widget_mut().layout(&mut tree, &renderer, &limits);
    let mut texts = Texts::default();
    let layout = iced::advanced::Layout::new(&node);
    widget
        .as_widget_mut()
        .operate(&mut tree, layout, &renderer, &mut texts);
    texts.0.retain(|text| !text.is_empty());
    texts.0
}

fn map(app: &mut App, source: Source, control: ControlRef) {
    let add = MappingEdit::Add {
        source,
        control,
        min: 0.0,
        max: 1.0,
    };
    let edit = ProjectEdit::EditMapping(add);
    assert!(crate::edit_actions::run_edit(app, Command::Edit(edit)));
}

pub(super) fn note(note: u8) -> Source {
    Source::Midi(MidiSource {
        channel: 1,
        message: MidiMessage::Note(note),
    })
}

/// Maps `source` to row `index`.
pub(super) fn map_row(app: &mut App, id: DeviceId, index: usize, source: Source) {
    let (track, list, _) = list(app, id).unwrap();
    let key = list.entries[index].key.clone();
    let event = EventRef { device: id, key };
    map(app, source, ControlRef::Event { track, event });
}

fn letter(name: &str) -> Source {
    let key = KeyName(name.into());
    Source::Key(KeySource { key })
}

#[test]
fn a_row_reads_its_name_or_message_its_lines_and_what_fires_it() {
    let (mut app, id, _) = app(9);
    expand(&mut app, id, false);
    let three = ["3 TRIGGERS", "1", "/go 1", "2", "Blackout"];
    let rest = ["abs /lx/blackout 1", "3", "/bang"];
    let all = |right: &[&'static str]| -> Vec<&str> { [&three[..], &rest, right].concat() };
    assert_eq!(
        words(&app, id),
        all(&["Message"]),
        "a named row has its message too"
    );
    map_row(&mut app, id, 1, letter("b"));
    let shown = words(&app, id);
    assert_eq!(shown[..2], ["3 TRIGGERS", "MAPPED"]);
    assert!(shown.contains(&"Key b".to_owned()), "{shown:?}");
    // A range over the list says its notes instead.
    let track = list(&app, id).unwrap().0;
    let range = ControlRef::EventList { track, device: id };
    map(&mut app, note(48), range);
    assert_eq!(words(&app, id)[1], "NOTES C2\u{2013}D2");
    // A block says how many more lines it has, in words, and more rows leave names one line.
    let rows = ["/cue/go 14\n/log 14\n-- lights", "/two\n/lines"].map(NewTriggerRow::message);
    let rows = Vec::from(rows);
    run(
        &mut app,
        id,
        TriggersEdit::Add { before: None, rows },
        None,
        "test",
    );
    let shown = words(&app, id);
    for word in ["/cue/go 14", "+2 lines", "/two", "+1 line"] {
        assert!(shown.contains(&word.to_owned()), "{word}: {shown:?}");
    }
    assert!(!shown.contains(&"abs /lx/blackout 1".to_owned()));
    expand(&mut app, id, true);
    assert_eq!(words(&app, id)[1], "MESSAGE");
}

#[test]
fn rename_and_delete_take_the_row_that_was_right_clicked() {
    for expanded in [false, true] {
        let mut rig = rig(expanded);
        for at in 0..3 {
            let pad = rig.pad(at);
            for x in [pad.x + 5.0, pad.x + 60.0] {
                rig.window
                    .click_with(Point::new(x, pad.center_y()), mouse::Button::Right);
                let target = MenuTarget::TriggerRow(rig.id, rig.keys[at].clone());
                assert_eq!(rig.window.app.menu_target(), Some(target));
                rig.window.app.close_overlay();
            }
        }
        rig.window
            .click_with(rig.pad(2).center(), mouse::Button::Right);
        rig.window.key(Key::Named(Named::ArrowDown));
        rig.window.key(Key::Named(Named::ArrowDown));
        rig.enter();
        assert_eq!(rig.names(), ["/go 1", "Blackout"]);
        rig.window.undo();
        assert_eq!(rig.names(), ["/go 1", "Blackout", "/bang"], "one step");
    }
}

/// Fire on Stop stands under Rename and Delete, ticked while it is on, and is one step each way.
#[test]
fn fire_on_stop_in_a_rows_menu_marks_that_row() {
    for expanded in [false, true] {
        let mut rig = rig(expanded);
        let marks = |rig: &Rig| -> Vec<bool> {
            let (_, list, _) = list(&rig.window.app, rig.id).unwrap();
            list.entries.iter().map(|row| row.on_stop).collect()
        };
        let offered = |rig: &Rig| -> Vec<(&str, bool)> {
            (menu_rows(&rig.window.app, rig.id, &rig.keys[1]).into_iter())
                .map(|entry| match entry {
                    Entry::Command { label, checked, .. } => (label, checked),
                    _ => unreachable!(),
                })
                .collect()
        };
        let menu = |on| [("Rename", false), ("Delete", false), ("Fire on Stop", on)];
        assert_eq!(offered(&rig), menu(false));
        for on in [true, false] {
            let at = rig.pad(1).center();
            rig.window.choose_in_menu(at, "Fire on Stop");
            assert_eq!(marks(&rig), [false, on, false]);
            assert_eq!(offered(&rig), menu(on));
        }
        rig.window.undo();
        assert_eq!(marks(&rig), [false, true, false], "one step");
        rig.window.undo();
        assert_eq!(marks(&rig), [false; 3], "one step");
        assert_eq!(rig.sent(), [""; 0], "nothing fired");
    }
}

/// The mark shows at the row's right, open and closed, and nothing else in the window changes with it. It
/// takes nothing of the note beside it.
#[test]
fn a_row_that_fires_on_a_stop_shows_a_mark_at_its_right() {
    for (expanded, mapped) in [(false, false), (true, false), (false, true), (true, true)] {
        let mut rig = rig(expanded);
        if mapped {
            let control = ControlRef::Event {
                track: list(&rig.window.app, rig.id).unwrap().0,
                event: EventRef {
                    device: rig.id,
                    key: rig.keys[1].clone(),
                },
            };
            let source = Source::Key(KeySource {
                key: KeyName("q".into()),
            });
            let (min, max) = (0.0, 1.0);
            let add = MappingEdit::Add {
                source,
                control,
                min,
                max,
            };
            let add = Command::Edit(ProjectEdit::EditMapping(add));
            assert!(crate::edit_actions::run_edit(&mut rig.window.app, add));
        }
        let width = rig.window.size().width as usize;
        let before = rig.window.pixels();
        let (id, row, on) = (rig.id, rig.keys[1].clone(), true);
        let _ = update(&mut rig.window.app, Action::OnStop(id, row, on));
        let after = rig.window.pixels();
        let pad = rig.pad(1);
        let row_width = if expanded {
            detail::TRIGGERS_EXPANDED_WIDTH
        } else {
            detail::TRIGGERS_WIDTH
        };
        let changed: Vec<_> = (before.chunks(4).zip(after.chunks(4)).enumerate())
            .filter(|(_, (a, b))| a != b)
            .map(|(at, _)| ((at % width) as f32, (at / width) as f32))
            .collect();
        assert!((20..=64).contains(&changed.len()), "{}", changed.len());
        for (x, y) in changed {
            assert!(pad.y <= y && y < pad.y + pad.height, "{y} in {pad:?}");
            let from_right = pad.x + row_width - x;
            assert!((0.0..=60.0).contains(&from_right), "{from_right}");
        }
    }
}

#[test]
fn delete_in_the_devices_menu_removes_the_device_and_the_key_the_selected_row() {
    let mut rig = rig(true);
    let title = rig.window.title(rig.id);
    let before = rig.window.app.project().clone();
    let row = rig.keys[1].clone();
    show_row(&mut rig.window.app, rig.id, row.clone());
    rig.window.choose_in_menu(title, "Delete");
    assert!(rig.window.app.project().device(rig.id).is_none());
    rig.window.undo();
    assert!(*rig.window.app.project() == before, "one step");
    // The undo leaves the device back, and not selected.
    rig.window.app.selection.devices = vec![rig.id];
    show_row(&mut rig.window.app, rig.id, row);
    rig.window.key(Key::Named(Named::Delete));
    assert_eq!(rig.names(), ["/go 1", "/bang"]);
}

/// Pictures of the face with no window: `QTABLE_FACE_PICTURES=<folder> cargo test -p qtable-gui
/// --features dev-hooks triggers_pictures -- --ignored`.
#[test]
#[ignore = "writes pictures into QTABLE_FACE_PICTURES"]
fn triggers_pictures() {
    let folder = std::env::var("QTABLE_FACE_PICTURES").expect("a folder");
    let folder = std::path::Path::new(&folder);
    let picture = |app: &App, id, name: &str, pointer: Option<(f32, f32)>| {
        let cursor = pointer.map_or(mouse::Cursor::Unavailable, |(x, y)| {
            mouse::Cursor::Available(Point::new(x, y))
        });
        write(drawn_under(app, id, cursor), folder, name);
    };
    let with = |rows: Vec<NewTriggerRow>| {
        let (mut app, id, keys) = app(9);
        run(&mut app, id, TriggersEdit::Remove(keys), None, "test");
        if !rows.is_empty() {
            run(
                &mut app,
                id,
                TriggersEdit::Add { before: None, rows },
                None,
                "test",
            );
        }
        expand(&mut app, id, false);
        app.selection.devices.clear();
        (app, id)
    };
    let named = |name: &str, text: &str| NewTriggerRow {
        name: name.into(),
        text: text.into(),
    };
    let few = || {
        vec![
            named("House to half", "/house 0.5"),
            named("Blackout", "abs /lx/blackout 1"),
            NewTriggerRow::message("/cue/go 14"),
        ]
    };
    let hit = |app: &mut App, id, at: usize| {
        let (track, list, _) = list(app, id).unwrap();
        let key = list.entries[at].key.clone();
        let event = EventRef { device: id, key };
        let later = std::time::Instant::now() + Duration::from_secs(60);
        app.event_feedback.fired(track, event, later);
    };
    let (mut app, id) = with(Vec::new());
    picture(&app, id, "empty", None);
    expand(&mut app, id, true);
    picture(&app, id, "empty-open", None);
    let point = |app: &mut App, id, at: usize| {
        let key = list(app, id).unwrap().1.entries[at].key.clone();
        app.device_chain.hovered = Some((id, Touched::Entry(key)));
    };
    let long = "/left/wash/fixture/12/intensity 0.75 0.5 0.25 1000";
    let shuffled = "/preset/load {shuffle(intro, verse, chorus, bridge, outro; song)}";
    let (mut app, id) = with(
        [
            "/{pick(0..48)}/debug/id",
            long,
            shuffled,
            "/house 0.5",
            "/fade {rand(0, 9)} 2000",
        ]
        .map(NewTriggerRow::message)
        .into(),
    );
    for (at, name) in [
        "foot-address",
        "foot-long",
        "foot-cut",
        "foot",
        "foot-braces",
    ]
    .into_iter()
    .enumerate()
    {
        point(&mut app, id, at);
        picture(&app, id, name, Some((100.0, 50.0 + 23.0 * at as f32)));
    }
    let mut surface = super::foot_tests::surface_rig();
    let rows = [
        "/fade {surface.opacity} 2000",
        "/cue/go {surface.cue}\nsurface.cue += 1",
    ];
    for (at, text) in rows.into_iter().enumerate() {
        let (row, text) = (surface.keys[at].clone(), text.into());
        let edit = TriggersEdit::Change { row, text };
        assert!(run(&mut surface.window.app, surface.id, edit, None, "test"));
        point(&mut surface.window.app, surface.id, at);
        let name = ["foot-surface", "foot-block"][at];
        picture(&surface.window.app, surface.id, name, None);
    }
    let (mut app, id) = with(few());
    picture(&app, id, "three", Some((150.0, 100.0)));
    expand(&mut app, id, true);
    hit(&mut app, id, 1);
    picture(&app, id, "three-open-hit", None);
    let cues = [
        "All stop",
        "Blackout",
        "Mute audio",
        "House lights up",
        "Next cue",
    ];
    let (mut app, id) = with(cues.iter().map(|name| named(name, "/cue")).collect());
    for (at, name) in ["1", "2", "3", "4", "5"].iter().enumerate() {
        map_row(&mut app, id, at, letter(name));
    }
    hit(&mut app, id, 3);
    picture(&app, id, "five", None);
    let mut rows = few();
    rows[2] = NewTriggerRow::message("/cue/go 14\n/log cue 14\n-- then the house lights");
    rows.push(named("Reset all", "abs /all/reset"));
    rows.extend((0..12).map(|n| NewTriggerRow::message(format!("/{n}/debug/id"))));
    let (mut app, id) = with(rows);
    map_row(&mut app, id, 1, letter("b"));
    map_row(&mut app, id, 2, note(36));
    point(&mut app, id, 1);
    picture(&app, id, "sixteen", Some((150.0, 63.0)));
    app.device_chain.hovered = None;
    expand(&mut app, id, true);
    picture(&app, id, "sixteen-open", None);
    let (_, sixteen, _) = list(&app, id).unwrap();
    let third = sixteen.entries[2].key.clone();
    select(&mut app, id, Some(third));
    picture(&app, id, "sixteen-open-block", None);
    select(&mut app, id, None);
    app.selection.devices.clear();
    expand(&mut app, id, false);
    crate::detail_switch::capture(&mut app, "device-off");
    picture(&app, id, "sixteen-off", None);
    crate::detail_switch::capture(&mut app, "device-off");
    let track = list(&app, id).unwrap().0;
    map(
        &mut app,
        note(48),
        ControlRef::EventList { track, device: id },
    );
    hit(&mut app, id, 2);
    picture(&app, id, "sixteen-range-hit", None);
    app.event_feedback = Default::default();
    crate::map_mode::update(&mut app, crate::map_mode::Action::Toggle);
    picture(&app, id, "sixteen-map", None);
    expand(&mut app, id, true);
    picture(&app, id, "sixteen-map-open", None);
}
