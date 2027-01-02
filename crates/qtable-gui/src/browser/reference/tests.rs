//! The Reference asked for from the Message field and from a Triggers row, through the whole window.
use super::*;
use crate::device_chain::triggers_face;
use crate::device_chain::typing_tests::Window;
use crate::drafts::{ClipField, DraftKey, TriggersField};
use iced::advanced::widget::operation;
use iced::keyboard::{self, Key, Modifiers, key::Named};
use iced::{Event, Point};
use qtable_engine::edit::{NewTriggerRow, ProjectEdit, TriggersEdit};
use qtable_engine::engine::Command;
use qtable_engine::model::NewDevice;

/// One at a time: each window holds the test's clock.
struct Typing {
    window: Window,
    key: DraftKey,
}

impl Typing {
    /// The Message field of a clip with no message lane selected, and the keys in it.
    fn message() -> Self {
        let mut app = crate::number_box_tests::load("tests/fixtures/lanes.ron");
        let (track, slot) = (app.project().tracks.iter())
            .find_map(|track| {
                let slot = track.slots.iter().position(|slot| slot.clip.is_some())?;
                Some((track.id, slot))
            })
            .unwrap();
        let open = Message::Grid(crate::grid::Action::OpenClip(track, slot));
        let _ = crate::update::update(&mut app, open);
        let events = crate::inspector::lane_view::EditorTab::Events;
        let tab = crate::inspector::Message::ChooseTab(track, slot, events);
        let _ = crate::update::update(&mut app, Message::Inspector(tab));
        Self::of(app, DraftKey::clip(track, slot, ClipField::Message))
    }

    /// The field of a Triggers device's only row, selected, or the one for a new row.
    fn triggers(new: bool) -> Self {
        let (mut app, id) = crate::device_chain::typing_tests::device(NewDevice::Triggers);
        let edit = TriggersEdit::Add {
            before: None,
            rows: vec![NewTriggerRow::message("/go 1")],
        };
        let edit = ProjectEdit::EditTriggers { device: id, edit };
        crate::edit_actions::run_edit(&mut app, Command::Edit(edit));
        let row = app
            .project()
            .device(id)
            .unwrap()
            .1
            .triggers()
            .unwrap()
            .entries[0]
            .key
            .clone();
        let choose = match new {
            true => triggers_face::Action::New(id),
            false => triggers_face::Action::Grab(id, row),
        };
        for action in [choose, triggers_face::Action::ReorderCancel] {
            let choose = Message::Device(crate::device_chain::Action::Triggers(action));
            let _ = crate::update::update(&mut app, choose);
        }
        Self::of(app, DraftKey::Triggers(id, TriggersField::Message))
    }

    fn of(app: App, key: DraftKey) -> Self {
        let mut typing = Self {
            window: Window::new(app),
            key,
        };
        let focus = &mut operation::focusable::focus::<()>(key.input_id());
        typing.window.operate(focus);
        typing
            .window
            .operate(&mut operation::text_input::select_all::<()>(key.input_id()));
        typing
    }

    fn ask(&mut self) {
        self.window
            .event(Event::Keyboard(keyboard::Event::KeyPressed {
                key: Key::Character("ß".into()),
                modified_key: Key::Character("?".into()),
                physical_key: keyboard::key::Physical::Unidentified(
                    keyboard::key::NativeCode::Unidentified,
                ),
                location: keyboard::Location::Standard,
                modifiers: Modifiers::COMMAND | Modifiers::SHIFT,
                text: Some("?".into()),
                repeat: false,
            }));
    }

    fn key(&mut self, key: Named) {
        self.window.key(Key::Named(key));
    }

    fn draft(&self) -> Option<&str> {
        self.window
            .app
            .drafts
            .values
            .get(&self.key)
            .map(String::as_str)
    }

    fn chosen(&self) -> Option<&'static str> {
        match self.window.app.browser.selected {
            Some(Item::Reference(Row::Entry(entry))) => Some(entry.form),
            _ => None,
        }
    }

    /// Chooses another row, as the arrows would in more presses.
    fn choose(&mut self, form: &str) {
        let entry = reference::all().iter().find(|entry| entry.form == form);
        let row = Item::Reference(Row::Entry(entry.unwrap()));
        crate::browser::choose(&mut self.window.app, row);
    }

    fn told(&self) -> Option<crate::script_tab::Told> {
        crate::script_tab::told(&self.window.app)
    }

    fn status(&self) -> &str {
        self.window.app.status.message().unwrap_or_default()
    }
}

#[test]
fn a_half_typed_message_waits_for_the_list_and_takes_a_name_from_it() {
    for open in [
        Typing::message,
        || Typing::triggers(false),
        || Typing::triggers(true),
    ] {
        let mut typing = open();
        let revision = typing.window.app.project_revision();
        typing.window.type_text("/a {ceil");
        typing.key(Named::Escape);
        typing.ask();
        assert_eq!(typing.chosen(), Some("ceil(x)"), "named before its bracket");
        assert_eq!(typing.window.app.focus, Focus::Browser);
        for key in [Named::ArrowDown, Named::ArrowUp, Named::ArrowDown] {
            typing.key(key);
        }
        assert_eq!(typing.draft(), Some("/a {ceil"));
        assert_eq!(
            typing.window.app.project_revision(),
            revision,
            "nothing is committed"
        );
        assert_eq!(typing.status(), "");
        typing.key(Named::Escape);
        for _ in 0..4 {
            typing.key(Named::Backspace);
        }
        assert_eq!(
            typing.draft(),
            Some("/a {"),
            "the keys are back where they were"
        );
        // With the list of names open.
        typing.ask();
        typing.choose("rand(a, b)");
        typing.window.hold(Key::Named(Named::Enter));
        assert_eq!(typing.draft(), Some("/a {rand("));
        // Held on, it is no second Return, which would put the message in the set half typed.
        typing.window.repeat(Key::Named(Named::Enter));
        assert_eq!(typing.window.app.project_revision(), revision);
        assert_eq!(typing.status(), "");
        typing.window.release(Key::Named(Named::Enter));
        typing.window.type_text("1, 2)}");
        assert_eq!(typing.draft(), Some("/a {rand(1, 2)}"));
        typing.key(Named::Enter);
        assert_ne!(
            typing.window.app.project_revision(),
            revision,
            "{}",
            typing.status()
        );
    }
}

#[test]
fn an_example_goes_on_a_line_of_its_own_and_a_new_row_takes_one() {
    for open in [Typing::message, || Typing::triggers(false)] {
        let mut typing = open();
        typing.window.type_text("/a 1");
        typing.ask();
        assert_eq!(typing.chosen(), Some("1  1.0  true  #FF8800"));
        typing.choose("+=  -=  *=");
        typing.key(Named::Enter);
        let put = "surface.count += 1\n/after {surface.count}";
        assert_eq!(typing.draft(), Some(format!("/a 1\n{put}").as_str()));
        // The last is selected, and typed over.
        typing.window.type_text("/b");
        assert_eq!(typing.draft(), Some("/a 1\nsurface.count += 1\n/b"));
        typing.ask();
        typing.choose("rand(a, b)");
        typing.key(Named::Enter);
        assert_eq!(typing.draft(), Some("/a 1\nsurface.count += 1\n/b{rand("));
    }
    let mut typing = Typing::triggers(true);
    typing.window.type_text("/a");
    typing.ask();
    typing.choose("+=  -=  *=");
    typing.key(Named::Enter);
    assert_eq!(typing.draft(), Some("/a"));
    assert!(
        typing.status().contains("line of its own"),
        "{}",
        typing.status()
    );
    typing.key(Named::Escape);
    for _ in 0..2 {
        typing.key(Named::Backspace);
    }
    typing.ask();
    typing.choose("+=  -=  *=");
    typing.key(Named::Enter);
    assert_eq!(typing.draft(), Some("surface.count += 1"));
}

#[test]
fn what_rows_alone_take_is_dim_for_a_message_and_isn_t_typed() {
    let mut typing = Typing::message();
    typing.window.type_text("/a {");
    typing.ask();
    let entry = |form| {
        reference::all()
            .iter()
            .find(|entry| entry.form == form)
            .unwrap()
    };
    for form in ["x", "swing 1/3", "hit.note", "voice"] {
        assert!(!takes(&typing.window.app, entry(form)), "{form}");
        typing.choose(form);
        typing.key(Named::Enter);
        assert_eq!(typing.draft(), Some("/a {"), "{form}");
        assert!(!typing.status().is_empty());
    }
    for form in ["rand(a, b)", "abs /path", "-- words"] {
        assert!(takes(&typing.window.app, entry(form)), "{form}");
    }
}

#[test]
fn a_full_block_takes_no_line_more() {
    let mut typing = Typing::message();
    let full = vec!["/a 1"; qtable_engine::model::MAX_MESSAGE_LINES].join("\n");
    let asked = Asked {
        key: typing.key,
        text: full,
        line: 0,
        caret: 0,
        single: false,
    };
    let task = ask(&mut typing.window.app, asked);
    typing.window.task(task);
    typing.choose("abs /path");
    typing.key(Named::Enter);
    assert_eq!(typing.draft(), None);
    assert!(
        typing.status().contains("at most 16 lines"),
        "{}",
        typing.status()
    );
}

#[test]
fn a_click_elsewhere_commits_what_waits_as_it_would_from_the_field() {
    let mut typing = Typing::message();
    let revision = typing.window.app.project_revision();
    typing.window.type_text("/late 1");
    typing.ask();
    assert_eq!(typing.window.app.project_revision(), revision);
    // The grid's empty ground.
    let at = Point::new(typing.window.size().width - 60.0, 250.0);
    typing.window.click(at);
    assert_ne!(typing.window.app.focus, Focus::Browser);
    assert_ne!(typing.window.app.project_revision(), revision);
    assert_eq!(typing.draft(), None);
    assert!(!waits(&typing.window.app));
    assert_eq!(typing.status(), "");
}

#[test]
fn the_info_view_tells_the_word_at_the_cursor_of_a_message() {
    for open in [Typing::message, || Typing::triggers(false)] {
        let mut typing = open();
        typing.window.app.chrome.info_open = true;
        let key = typing.key;
        typing
            .window
            .operate(&mut operation::focusable::focus::<()>(key.input_id()));
        typing
            .window
            .operate(&mut operation::text_input::select_all::<()>(key.input_id()));
        typing.window.type_text("/a {ceil(1.5)} on");
        let head = |typing: &Typing| typing.told().map(|told| told.head);
        assert_eq!(head(&typing).as_deref(), Some("1  1.0  true  #FF8800"));
        for _ in 0..11 {
            typing.key(Named::ArrowLeft);
        }
        assert_eq!(head(&typing).as_deref(), Some("ceil(x)"));
        for _ in 0..5 {
            typing.key(Named::ArrowLeft);
        }
        let told = typing.told().unwrap();
        assert_eq!(
            (told.head.as_str(), told.example.as_str()),
            ("/path values", "/light 1")
        );
        // From the list the example is a message's too, and ⌘C copies that.
        typing.ask();
        assert_eq!(typing.told().unwrap().example, "/light 1");
        let (app, entry) = (&typing.window.app, reference::all().iter());
        let path = entry.clone().find(|entry| entry.form == "/path values");
        assert_eq!(example(app, path.unwrap()), "/light 1");
        typing.key(Named::Escape);
        assert_eq!(head(&typing).as_deref(), Some("/path values"));
    }
}

#[test]
fn return_on_a_name_that_stands_in_a_message_completes_it_or_adds_nothing() {
    for open in [
        Typing::message,
        || Typing::triggers(false),
        || Typing::triggers(true),
    ] {
        for (typed, then) in [
            ("/a {ra", "/a {rand(!"),
            ("/a {rand", "/a {rand(!"),
            ("/a {1 + ", "/a {1 + rand(!"),
        ] {
            let mut typing = open();
            typing.window.type_text(typed);
            typing.ask();
            typing.choose("rand(a, b)");
            typing.key(Named::Enter);
            typing.window.type_text("!");
            assert_eq!(typing.draft(), Some(then));
        }
        let mut typing = open();
        typing.window.type_text("/a {hit.n");
        typing.ask();
        assert_eq!(typing.chosen(), Some("hit.n"));
        typing.key(Named::Enter);
        typing.window.type_text("!");
        assert_eq!(typing.draft(), Some("/a {hit.n!"));
    }
}
