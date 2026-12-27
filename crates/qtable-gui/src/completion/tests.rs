//! The list through the whole window: real key presses and clicks on a field with the keyboard, what
//! they publish going through the app's own update.
use super::*;
use crate::app::App;
use crate::control_focus::View;
use crate::device_chain::typing_tests::Window;
use crate::drafts::{ControlId, DraftKey};
use crate::inspector::message_field;
use crate::messages::Message;
use crate::number_box_tests as boxes;
use iced::keyboard::{Key, Modifiers, key::Named};
use iced::{Event, Point, Rectangle, mouse};
use qtable_engine::model::{
    Control, EntryKey, EnumOption, FieldDef, FieldKey, FieldType, OscAddress, OscArgument,
    ParameterDef, PathVariable, Project, SendMode, VariableKey, VariableValues,
};

const TRACK: TrackId = TrackId(1);

fn field(key: &str, ty: FieldType, control: Control, default: OscArgument) -> FieldDef {
    let mut field = FieldDef::new(FieldKey(key.into()), ty, true);
    field.control = control;
    field.default = default;
    field
}

fn number(key: &str, range: [f64; 2], default: f32) -> FieldDef {
    let default = OscArgument::Float(default);
    let mut field = field(key, FieldType::Float, Control::Slider, default);
    field.range = Some(range);
    field
}

fn whole(key: &str, default: i32) -> FieldDef {
    let default = OscArgument::Int(default);
    let mut field = field(key, FieldType::Int, Control::NumberBox, default);
    field.range = Some([0.0, 16.0]);
    field
}

fn options(names: &[&str], default: &str) -> FieldDef {
    let text = |name: &str| OscArgument::String(name.into());
    let mut field = field("v", FieldType::String, Control::Enum, text(default));
    let option = |name: &&str| EnumOption {
        label: (*name).into(),
        value: text(name),
    };
    field.options = names.iter().map(option).collect();
    field
}

fn parameter(key: &str, name: &str, fields: Vec<FieldDef>) -> ParameterDef {
    ParameterDef {
        key: EntryKey(key.into()),
        name: name.into(),
        path: OscAddress::Relative(format!("/{key}")),
        fields,
        send_mode: SendMode::Continuous,
        description: String::new(),
        source: None,
    }
}

/// The Surface of the design's pictures, on a track with a clip.
pub(crate) fn desk(change: impl FnOnce(&mut Project)) -> App {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut project = qtable_engine::file::load(root.join("tests/fixtures/setters.ron")).unwrap();
    let mut track = project.tracks.remove(0);
    track.path = qtable_engine::model::Path::new("/desk/left").unwrap();
    track.devices.truncate(1);
    let device = &mut track.devices[0];
    let id = device.id;
    device.name = "Desk".into();
    let variable = |name: &str, values: &str| {
        let values = VariableValues::parse(values).unwrap();
        PathVariable::new(VariableKey(name.into()), name, values)
    };
    let surface = device.kind.surface_mut().unwrap();
    surface.values = Default::default();
    surface.variables = vec![variable("box", "0..48"), variable("side", "left, right")];
    let looks = ["still", "warm", "cold", "strobe"];
    let track_number = || {
        let mut field = whole("track", 3);
        field.name = "Track".into();
        field
    };
    let mute = OscArgument::Bool(false);
    let mute = field("v", FieldType::Bool, Control::Toggle, mute);
    let keys = [
        (
            "level",
            "Level",
            vec![track_number(), number("v", [0.0, 1.0], 0.4)],
        ),
        ("tilt", "Tilt", vec![number("v", [0.0, 180.0], 90.0)]),
        ("mute", "Mute", vec![track_number(), mute]),
        ("look", "Look", vec![options(&looks, "warm")]),
        ("cue", "Cue", vec![whole("v", 5)]),
    ];
    let keys = keys.map(|(key, name, fields)| parameter(key, name, fields));
    let mut view = track
        .surface_view_mut(&mut project.definitions, id)
        .unwrap();
    view.definition_mut().parameters = keys.into();
    let clip = track.slots[0].clip.as_mut().unwrap();
    clip.lanes.clear();
    clip.events.clear();
    clip.name = "Go and Flash".into();
    project.tracks.insert(0, track);
    change(&mut project);
    project.seed_values();
    let engine = qtable_engine::engine::Engine::new(project).unwrap();
    App::new(engine, "120.00".into(), None)
}

/// The window with that clip open and the keyboard in the empty Message field.
pub(crate) fn message_field(change: impl FnOnce(&mut Project)) -> Typing {
    let mut app = desk(change);
    let open = crate::grid::Action::OpenClip(TRACK, 0);
    boxes::send(&mut app, Message::Grid(open));
    app.chrome.info_open = true;
    crate::inspector::event_editor::reconcile(&mut app);
    let mut window = Window::new(app);
    let key = message_field::key(TRACK, 0);
    let field = ControlId::field(View::Clip, key);
    let face = window.bounds(field);
    window.click(face.center());
    Typing {
        window,
        place: Place::Field(field, key),
    }
}

/// The keyboard in an empty slot, after `/`.
pub(crate) fn slot(change: impl FnOnce(&mut Project)) -> Typing {
    let mut app = desk(|project| {
        project.tracks[0].slots[0].clip = None;
        change(project);
    });
    app.chrome.info_open = true;
    boxes::send(
        &mut app,
        Message::Grid(crate::grid::Action::Select(TRACK, 0)),
    );
    let mut window = Window::new(app);
    window.key(Key::Character("/".into()));
    let place = Place::Slot;
    Typing { window, place }
}

/// The keyboard in a Triggers device beside the Surface: in the text of its row, or in the field for
/// a new one.
pub(crate) fn triggers(row: bool, change: impl FnOnce(&mut Project)) -> Typing {
    use crate::drafts::TriggersField;
    use qtable_engine::edit::{NewTriggerRow, ProjectEdit, TriggersEdit};
    use qtable_engine::engine::Command;
    let mut app = desk(change);
    app.chrome.info_open = true;
    boxes::send(
        &mut app,
        Message::Grid(crate::grid::Action::SelectTrack(TRACK, false)),
    );
    let edit = |app: &mut App, edit| {
        assert!(crate::edit_actions::run_edit(app, Command::Edit(edit)));
    };
    // Ahead of the Surface, whose face would push it out of the window.
    let surface = app.project().tracks[0].devices[0].id;
    edit(
        &mut app,
        ProjectEdit::AddDevice {
            track: TRACK,
            kind: qtable_engine::model::NewDevice::Triggers,
            at: Some(qtable_engine::model::ChainGap::Before(surface)),
        },
    );
    let device = app.project().tracks[0].devices[0].id;
    let expanded = true;
    edit(
        &mut app,
        ProjectEdit::SetDeviceExpanded { device, expanded },
    );
    let rows = vec![NewTriggerRow::message("/go")];
    let add = TriggersEdit::Add { before: None, rows };
    edit(&mut app, ProjectEdit::EditTriggers { device, edit: add });
    if row {
        let key = trigger_rows(&app)[0].key.clone();
        crate::device_chain::triggers_face::show_row(&mut app, device, key);
    }
    let mut window = Window::new(app);
    let key = DraftKey::Triggers(device, TriggersField::Message);
    let field = ControlId::field(View::Track, key);
    let face = window.bounds(field);
    window.click(face.center());
    let mut typing = Typing {
        window,
        place: Place::Field(field, key),
    };
    if row {
        typing.times(Named::Backspace, "/go".len());
    }
    typing
}

fn trigger_rows(app: &App) -> &[qtable_engine::model::TriggerRow] {
    let devices = &app.project().tracks[0].devices;
    let list = devices.iter().find_map(|device| device.triggers());
    &list.unwrap().entries
}

/// The keyboard on the second line of the Message field's block.
fn block_line(change: fn(&mut Project)) -> Typing {
    let mut typing = message_field(change);
    typing.text("/first");
    typing
        .window
        .chord(Key::Named(Named::Enter), Modifiers::SHIFT);
    typing
}

/// Every place the list opens, by name, each with an empty line to type in. One window at a time: they
/// share the test's clock.
type Opens = fn(fn(&mut Project)) -> Typing;
const PLACES: [(&str, Opens); 5] = [
    ("the Message field", |change| message_field(change)),
    ("a line of its block", block_line),
    ("a slot", |change| {
        let mut typing = slot(change);
        typing.named(Named::Backspace);
        typing
    }),
    ("a Triggers row", |change| triggers(true, change)),
    ("a new Triggers row", |change| triggers(false, change)),
];

/// Where a test types.
enum Place {
    Field(ControlId, DraftKey),
    Slot,
}

pub(crate) struct Typing {
    pub(crate) window: Window,
    place: Place,
}

impl Typing {
    fn face(&self) -> Rectangle {
        match self.place {
            Place::Field(field, _) => self.window.bounds(field),
            Place::Slot => panic!("the slot's field is no control"),
        }
    }

    pub(crate) fn text(&mut self, text: &str) {
        self.window.type_text(text);
    }

    fn named(&mut self, name: Named) {
        self.window.key(Key::Named(name));
    }

    fn times(&mut self, name: Named, times: usize) {
        for _ in 0..times {
            self.named(name);
        }
    }

    fn draft(&self) -> Option<&str> {
        let app = &self.window.app;
        match self.place {
            Place::Field(_, key) => app.drafts.values.get(&key).map(String::as_str),
            Place::Slot => (app.clip_actions.renaming).map(|_| app.clip_actions.draft.as_str()),
        }
    }

    /// The line typed last: a block has others above it.
    fn line(&self) -> &str {
        self.draft()
            .unwrap_or_default()
            .lines()
            .next_back()
            .unwrap_or_default()
    }

    /// The last line that was committed in the place this types in.
    fn committed(&self) -> String {
        let block = match self.place {
            Place::Field(_, DraftKey::Triggers(..)) => trigger_rows(&self.window.app)
                .last()
                .map(|row| row.block.text()),
            _ => self.lanes().pop(),
        };
        let block = block.unwrap_or_default();
        block.lines().next_back().unwrap_or_default().to_owned()
    }

    /// Whether the list is open, by what the Info View was told and by what lies over the window (which
    /// may be a tooltip, where the pointer rests).
    fn is_open(&mut self) -> bool {
        let told = self.told().is_some();
        assert!(!told || self.window.covered());
        told
    }

    /// What the lit row types, as the Info View has it.
    fn lit(&mut self) -> Option<String> {
        self.is_open();
        Some(self.told()?.head.clone())
    }

    fn told(&self) -> Option<&Told> {
        match self.window.app.info.subject() {
            Some(Subject::Offer(told)) => Some(told),
            _ => None,
        }
    }

    fn lanes(&self) -> Vec<String> {
        let clip = self.window.app.project().clip(TRACK, 0);
        let lanes = clip.into_iter().flat_map(|clip| &clip.lanes);
        let lanes = lanes.filter_map(|lane| lane.message());
        lanes.map(|lane| lane.block.text()).collect()
    }
}

fn typing() -> Typing {
    message_field(|_| {})
}

/// The Surface's options with one that another begins with.
fn warmer(project: &mut Project) {
    let track = &mut project.tracks[0];
    let id = track.devices[0].id;
    let mut view = track
        .surface_view_mut(&mut project.definitions, id)
        .unwrap();
    let look = view.definition_mut().parameters.iter_mut();
    let look = look.into_iter().find(|p| p.key.0 == "look").unwrap();
    look.fields = vec![options(&["still", "warm", "warmer"], "warm")];
}

#[test]
fn a_brace_opens_the_list_and_return_types_the_lit_row_and_commits_nothing() {
    let mut typing = typing();
    let before = typing.lanes();
    typing.text("/fade ");
    assert!(!typing.is_open());
    typing.text("{");
    assert_eq!(typing.lit().as_deref(), Some("surface."));
    typing.named(Named::Enter);
    // A scope goes in with its dot, and the list of its names opens.
    assert_eq!(typing.draft(), Some("/fade {surface."));
    assert_eq!(typing.lit().as_deref(), Some("surface.level.track"));
    typing.times(Named::ArrowDown, 2);
    assert_eq!(typing.lit().as_deref(), Some("surface.tilt"));
    typing.named(Named::Enter);
    assert_eq!(typing.draft(), Some("/fade {surface.tilt"));
    assert!(!typing.is_open());
    assert_eq!(typing.lanes(), before, "nothing committed yet");
    // The caret stands after what was typed, and the field still has the keyboard.
    typing.text("}");
    assert_eq!(typing.draft(), Some("/fade {surface.tilt}"));
    typing.named(Named::Enter);
    assert_eq!(typing.lanes().last().unwrap(), "/fade {surface.tilt}");
}

#[test]
fn a_function_goes_in_with_its_bracket_open_in_the_middle_of_a_line() {
    let mut typing = typing();
    typing.text("/fade {} 1");
    typing.times(Named::ArrowLeft, 3);
    assert!(
        !typing.is_open(),
        "a caret moved into finished text opens nothing"
    );
    typing.text("ro");
    assert_eq!(typing.lit().as_deref(), Some("round(x)"));
    typing.named(Named::Tab);
    assert_eq!(typing.draft(), Some("/fade {round(} 1"));
    typing.text("2.5)");
    assert_eq!(typing.draft(), Some("/fade {round(2.5)} 1"));
}

#[test]
fn return_on_a_row_that_is_exactly_typed_closes_the_list_and_commits() {
    let mut typing = message_field(warmer);
    typing.text("surface.look = warm");
    assert!(typing.is_open(), "a longer option begins so");
    typing.named(Named::Enter);
    assert!(!typing.is_open());
    assert_eq!(typing.lanes().last().unwrap(), "surface.look = warm");
    assert_eq!(typing.draft(), None);
}

#[test]
fn down_and_up_move_the_lit_row_and_stop_at_the_ends() {
    let mut typing = typing();
    typing.text("/fade {surface.");
    typing.named(Named::ArrowUp);
    assert_eq!(typing.lit().as_deref(), Some("surface.level.track"));
    typing.named(Named::ArrowDown);
    assert_eq!(typing.lit().as_deref(), Some("surface.level.v"));
    typing.times(Named::ArrowDown, 20);
    assert_eq!(typing.lit().as_deref(), Some("surface.cue"));
    // Typing starts again from the best row.
    typing.text("m");
    assert_eq!(typing.lit().as_deref(), Some("surface.mute.track"));
}

#[test]
fn escape_closes_the_list_alone_and_the_next_one_is_the_fields() {
    let mut typing = typing();
    typing.text("/fade {su");
    assert!(typing.is_open());
    typing.named(Named::Escape);
    assert!(!typing.is_open());
    assert_eq!(typing.draft(), Some("/fade {su"));
    // The field kept the keyboard, and the word goes on being completed.
    typing.text("r");
    assert_eq!(typing.lit().as_deref(), Some("surface."));
    typing.named(Named::Escape);
    typing.named(Named::Escape);
    assert_eq!(typing.draft(), None, "cancelled, as without a list");
}

#[test]
fn shift_return_closes_the_list_and_adds_a_line() {
    let mut typing = typing();
    typing.text("/fade {surface.");
    assert!(typing.is_open());
    typing
        .window
        .chord(Key::Named(Named::Enter), Modifiers::SHIFT);
    assert_eq!(typing.draft(), Some("/fade {surface.\n"));
    assert!(!typing.is_open());
}

#[test]
fn a_command_key_passes_the_open_list() {
    let mut typing = typing();
    typing.text("/fade {");
    // As a keyboard sends it: the field reads the modifiers from their own event.
    let held = iced::keyboard::Event::ModifiersChanged(Modifiers::COMMAND);
    typing.window.event(Event::Keyboard(held));
    let lit = typing.lit();
    assert!(lit.is_some());
    let down = Key::Named(Named::ArrowDown);
    typing.window.chord(down, Modifiers::COMMAND);
    assert_eq!(typing.lit(), lit, "the list leaves it to the window");
    let all = Key::Character("a".into());
    typing.window.chord(all, Modifiers::COMMAND);
    assert!(
        !typing.is_open(),
        "everything is selected, so no word is being typed"
    );
    assert_eq!(typing.draft(), Some("/fade {"));
}

#[test]
fn the_list_follows_the_caret_and_closes_as_it_leaves_the_word() {
    let mut typing = typing();
    typing.text("/fade {surface.ti");
    assert!(typing.is_open());
    typing.named(Named::ArrowLeft);
    assert!(typing.is_open(), "still in the word");
    typing.times(Named::ArrowLeft, 4);
    assert!(!typing.is_open());
    typing.times(Named::ArrowRight, 5);
    assert!(!typing.is_open(), "a caret alone opens nothing");
}

/// The centre of the list's row at `at` of those in sight.
fn row(list: Rectangle, at: usize) -> Point {
    Point::new(list.center_x(), list.y + 1.0 + 20.0 * (at as f32 + 0.5))
}

#[test]
fn a_click_on_a_row_types_it_and_the_keyboard_stays_in_the_field() {
    let mut typing = typing();
    let before = typing.lanes();
    typing.text("/fade {surface.");
    let list = typing.window.cover().unwrap();
    typing.window.click(row(list, 2));
    assert_eq!(typing.draft(), Some("/fade {surface.tilt"));
    assert!(!typing.is_open());
    typing.text(" * 2}");
    assert_eq!(typing.draft(), Some("/fade {surface.tilt * 2}"));
    assert_eq!(typing.lanes(), before);
}

#[test]
fn a_press_elsewhere_closes_the_list_and_goes_where_it_was_aimed() {
    let mut typing = typing();
    typing.text("/fade 1 {pick");
    assert!(typing.is_open());
    let face = typing.face();
    // On the field itself, at its start: the caret moves there.
    typing
        .window
        .click(Point::new(face.x + 60.0, face.center_y()));
    assert!(!typing.window.covered());
    assert_eq!(typing.draft(), Some("/fade 1 {pick"));
    // And within the word: the list opens again at the next edit, not at a press.
    typing.named(Named::End);
    typing.named(Named::Backspace);
    let list = typing.window.cover().unwrap();
    let word = Point::new(list.x + 16.0, face.center_y());
    typing.window.click(word);
    assert!(!typing.window.covered());
}

#[test]
fn the_pointer_lights_a_row_and_the_wheel_scrolls() {
    let mut typing = typing();
    typing.text("/fade {");
    let list = typing.window.cover().unwrap();
    let at = |typing: &mut Typing, row_at| {
        typing.window.cursor = row(list, row_at);
        let position = typing.window.cursor;
        typing
            .window
            .event(Event::Mouse(mouse::Event::CursorMoved { position }));
        typing.lit()
    };
    assert_eq!(at(&mut typing, 1).as_deref(), Some("var."));
    let delta = mouse::ScrollDelta::Lines { x: 0.0, y: -2.0 };
    typing
        .window
        .event(Event::Mouse(mouse::Event::WheelScrolled { delta }));
    assert_eq!(at(&mut typing, 0).as_deref(), Some("hit.n"));
    // Down brings the next row in sight from wherever the list was scrolled to.
    typing.times(Named::ArrowDown, 9);
    typing.named(Named::Enter);
    assert_eq!(typing.draft(), Some("/fade {chance("));
}

#[test]
fn an_undo_under_the_list_closes_it() {
    let mut typing = typing();
    typing.text("/fade {su");
    assert!(typing.is_open());
    let key = message_field::key(TRACK, 0);
    // To another line with a name where the caret stands.
    let other = "/mix {clam".to_owned();
    typing.window.app.drafts.values.insert(key, other);
    assert!(!typing.window.covered());
    // Told at the next event the window hears.
    typing.window.event(Event::Mouse(mouse::Event::CursorMoved {
        position: Point::ORIGIN,
    }));
    assert_eq!(typing.told(), None);
    assert!(!typing.window.covered());
}

#[test]
fn a_long_list_opens_above_the_line_and_a_short_one_below_each_under_its_word() {
    let mut typing = typing();
    typing.text("/fade {");
    let face = typing.face();
    let long = typing.window.cover().unwrap();
    assert!(long.y + long.height <= face.y, "{long:?} above {face:?}");
    // Eight rows and the foot.
    assert_eq!(long.height, 8.0 * 20.0 + 16.0 + 2.0);
    typing.text("ro");
    let short = typing.window.cover().unwrap();
    assert!(short.y >= face.y + face.height, "{short:?} below {face:?}");
    assert_eq!(short.height, 22.0);
    assert_eq!(short.x, long.x, "both start where the word does");
    typing.text("und(surface.");
    let after = typing.window.cover().unwrap();
    assert!(after.x > short.x + 40.0, "{after:?} under the key");
}

/// What the Info View says of the lit row, and its example.
fn texts(typing: &Typing) -> [String; 2] {
    let app = &typing.window.app;
    let told = typing.told().unwrap();
    crate::info::offer_texts(app.project(), &app.snapshot.automation, told)
}

#[test]
fn the_info_view_tells_the_lit_row_and_its_value_now() {
    let mut typing = typing();
    typing.text("/fade {surface.ti");
    let [said, example] = texts(&typing);
    assert_eq!(
        said,
        "Tilt on Desk, a Float. Reads the value in force at the hit's beat; now 90.00."
    );
    assert_eq!(example, "{surface.tilt}");
    typing.named(Named::Escape);
    assert_eq!(typing.told(), None);
    let mut typing = self::typing();
    typing.text("surface.look = c");
    let [said, example] = texts(&typing);
    assert_eq!(
        said,
        "Look on Desk, an Enum. A setter takes one of its options: still, warm, cold, strobe; now warm."
    );
    assert_eq!(example, "surface.look = cold");
}

#[test]
fn the_keys_work_in_every_place_the_list_opens() {
    for (place, open) in PLACES {
        let mut typing = open(|_| {});
        typing.text("/fade {surface.");
        assert_eq!(
            typing.lit().as_deref(),
            Some("surface.level.track"),
            "{place}"
        );
        typing.named(Named::ArrowDown);
        assert_eq!(typing.lit().as_deref(), Some("surface.level.v"), "{place}");
        typing.named(Named::ArrowUp);
        typing.named(Named::Tab);
        assert_eq!(typing.line(), "/fade {surface.level.track", "{place}");
        assert!(!typing.is_open(), "{place}");
        typing.text(" + cl");
        typing.named(Named::Escape);
        assert!(!typing.is_open(), "{place}");
        assert_eq!(typing.line(), "/fade {surface.level.track + cl", "{place}");
        typing.text("a");
        assert_eq!(
            typing.lit().as_deref(),
            Some("clamp(x, low, high)"),
            "{place}"
        );
        typing.named(Named::Enter);
        assert_eq!(
            typing.line(),
            "/fade {surface.level.track + clamp(",
            "{place}"
        );
        typing.text("su");
        let list = typing.window.cover().unwrap();
        typing.window.click(row(list, 0));
        assert_eq!(
            typing.line(),
            "/fade {surface.level.track + clamp(surface.",
            "{place}"
        );
        typing.text("tilt, 0, 1)}");
        assert!(!typing.is_open(), "{place}");
        let whole = "/fade {surface.level.track + clamp(surface.tilt, 0, 1)}";
        assert_eq!(typing.line(), whole, "{place}");
        assert_ne!(typing.committed(), whole, "{place}: nothing committed yet");
        typing.named(Named::Enter);
        assert_eq!(typing.committed(), whole, "{place}");
    }
}

/// Keys as a test writes them: letters, and a sign for each that types none.
fn keys(written: &str) -> Vec<(Key, Modifiers)> {
    let mut held = Modifiers::NONE;
    let mut keys = vec![];
    for sign in written.chars() {
        let key = match sign {
            '\u{21e7}' => {
                held = Modifiers::SHIFT;
                continue;
            }
            '⇑' => Key::Named(Named::Shift),
            '⇥' => Key::Named(Named::Tab),
            '⏎' => Key::Named(Named::Enter),
            '␛' => Key::Named(Named::Escape),
            '↓' => Key::Named(Named::ArrowDown),
            '↑' => Key::Named(Named::ArrowUp),
            '←' => Key::Named(Named::ArrowLeft),
            '⌫' => Key::Named(Named::Backspace),
            letter => Key::Character(letter.to_string().into()),
        };
        keys.push((key, std::mem::replace(&mut held, Modifiers::NONE)));
    }
    keys
}

/// Orders of keys, each to end the same however many come in one frame.
const ORDERS: [&str; 17] = [
    // The three found on 2026-12-27, tried in every place; the rest in the Message field.
    "/a {surface.til⏎}⏎",
    "/a {su⇥o",
    "surface.look = wa⇥⏎",
    "/a {su⇥ti⇥}⏎",
    "/a {su⏎ti⏎}⏎",
    "surface.look = wa⏎⏎",
    "s⇥ti⇥ += 0.1⏎",
    "/a {surface.↓⇥ + cl⏎su⇥",
    "/a {surface.↓↓↑⏎}",
    "/a {su␛r⇥",
    "/a {sux⌫⇥",
    "/a {surface.til←⇥",
    "/a {surface.le⇥⌫⌫",
    "/a {surface.tilt}⏎",
    "/a 1⏎",
    "/a {su⇥ti⇥}⇧⏎",
    // Shift goes down for the brace, a press nothing takes.
    "/a ⇑{su⇥ti",
];

/// What `order` comes to in the place `open` gives, `first` keys in one frame and then `each` a frame: the
/// text, the commit, the row the Info View tells and whether anything lies over the window.
fn ends(
    open: Opens,
    order: &str,
    (first, each): (usize, usize),
) -> (Option<String>, String, Option<String>, bool) {
    let mut typing = open(warmer);
    let keys = keys(order);
    let (start, rest) = keys.split_at(first);
    typing.window.at_once(start.iter().cloned());
    for some in rest.chunks(each) {
        typing.window.at_once(some.iter().cloned());
    }
    let draft = typing.draft().map(str::to_owned);
    let lit = typing.told().map(|told| told.head.clone());
    let over = typing.window.covered();
    (draft, typing.committed(), lit, over)
}

#[test]
fn keys_typed_fast_do_what_they_do_typed_slowly() {
    let mut wrong = vec![];
    for order in ORDERS {
        let slow = ends(PLACES[0].1, order, (0, 1));
        // All in one frame, or two and two, from the first key or from the second.
        for frames in [(0, usize::MAX), (0, 2), (1, 2)] {
            let fast = ends(PLACES[0].1, order, frames);
            if fast != slow {
                wrong.push(format!("{order} {frames:?}:\n  {fast:?}\n  not {slow:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn keys_typed_fast_do_what_they_do_typed_slowly_in_every_other_place() {
    let mut wrong = vec![];
    for (place, open) in PLACES.into_iter().skip(1) {
        for order in &ORDERS[..3] {
            let slow = ends(open, order, (0, 1));
            let fast = ends(open, order, (0, usize::MAX));
            if fast != slow {
                wrong.push(format!("{place}, {order}:\n  {fast:?}\n  not {slow:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The next line isn't built yet: what is typed for it goes nowhere, and never into the line above.
#[test]
fn keys_in_one_frame_with_a_new_line_stay_out_of_the_line_above() {
    let mut typing = typing();
    typing.window.at_once(keys("/a 1⇧⏎/b"));
    assert_eq!(typing.draft(), Some("/a 1\n"));
    typing.text("/c 2");
    typing.named(Named::Enter);
    assert_eq!(typing.lanes().last().unwrap(), "/a 1\n/c 2");
}

/// Return has given the line away: a key after it leaves no draft behind.
#[test]
fn keys_in_one_frame_with_a_commit_start_no_new_draft() {
    let mut typing = typing();
    typing.window.at_once(keys("/a 1⏎b"));
    assert_eq!(typing.committed(), "/a 1");
    assert_eq!(typing.draft(), None);
}

#[test]
fn a_setter_completes_and_an_option_typed_whole_commits_in_every_place() {
    for (place, open) in PLACES {
        let mut typing = open(warmer);
        typing.text("s");
        assert_eq!(typing.lit().as_deref(), Some("surface."), "{place}");
        typing.named(Named::Enter);
        typing.text("lo");
        typing.named(Named::Enter);
        assert_eq!(typing.line(), "surface.look", "{place}");
        typing.text(" = ");
        assert_eq!(typing.lit().as_deref(), Some("surface.look"), "{place}");
        typing.named(Named::ArrowDown);
        typing.named(Named::Enter);
        assert_eq!(typing.line(), "surface.look = warm", "{place}");
        // Typed by hand, a longer option still begins so: Return closes the list and commits.
        typing.named(Named::Backspace);
        typing.text("m");
        assert!(typing.is_open(), "{place}");
        typing.named(Named::Enter);
        assert!(!typing.is_open(), "{place}");
        assert_eq!(typing.committed(), "surface.look = warm", "{place}");
    }
}

#[test]
fn a_line_of_a_block_takes_the_arrows_only_while_no_list_is_open() {
    let mut typing = typing();
    typing.text("/first");
    typing
        .window
        .chord(Key::Named(Named::Enter), Modifiers::SHIFT);
    typing.text("/second {surface.");
    typing.named(Named::ArrowUp);
    typing.named(Named::Escape);
    typing.named(Named::ArrowUp);
    typing.text("!");
    assert_eq!(typing.draft(), Some("/first!\n/second {surface."));
}

#[test]
fn a_slots_list_hangs_under_the_slot_and_a_blocks_never_covers_its_line() {
    let mut slot = slot(|_| {});
    slot.text("fade {");
    let list = slot.window.cover().unwrap();
    assert!(list.y > 80.0 && list.y < 90.0, "{list:?} under the slot");
    let mut block = message_field(|_| {});
    block.text("/first");
    block
        .window
        .chord(Key::Named(Named::Enter), Modifiers::SHIFT);
    block.text("/second {");
    let stack = block.face();
    let list = block.window.cover().unwrap();
    let line = stack.y + stack.height - 20.0;
    assert!(
        list.y + list.height <= line,
        "{list:?} above the last line of {stack:?}"
    );
    assert!(list.y + list.height > stack.y, "it may cover the others");
}

#[test]
fn in_a_low_window_the_list_shows_fewer_rows_and_leaves_the_line_in_sight() {
    // Lower than the app lets a window be, where the list has less than eight rows on either side.
    let mut typing = triggers(true, |_| {});
    let size = iced::Size::new(typing.window.size().width, 260.0);
    typing.window = typing.window.sized(size);
    typing.text("/fade {");
    let (face, list) = (typing.face(), typing.window.cover().unwrap());
    assert!(list.y >= face.y + face.height, "{list:?} under {face:?}");
    assert!(list.y + list.height <= size.height, "{list:?}");
    assert_eq!(
        list.height,
        5.0 * 20.0 + 16.0 + 2.0,
        "five rows and the foot"
    );
}

#[test]
fn a_new_rows_brace_may_open_a_fill_so_the_list_waits_for_a_name() {
    let mut typing = triggers(false, |_| {});
    typing.text("/cue/{");
    assert!(!typing.is_open());
    typing.text("1..3}");
    assert!(!typing.is_open());
    typing.named(Named::Enter);
    let rows = trigger_rows(&typing.window.app).len();
    assert_eq!(rows, 1 + 3, "a row of each");
    // The field has the keyboard still, and a name of the language opens it.
    typing.text("/cue {s");
    assert!(!typing.is_open());
    typing.text("u");
    assert_eq!(typing.lit().as_deref(), Some("surface."));
}

#[test]
fn a_clips_name_offers_nothing() {
    let mut typing = typing();
    let renames = crate::messages::EditMessage::BeginRenameClip;
    let task = crate::update::update(&mut typing.window.app, Message::Edit(renames));
    typing.window.task(task);
    typing.place = Place::Slot;
    typing.text("surface.");
    assert_eq!(typing.draft(), Some("surface."));
    assert!(!typing.is_open());
}

/// The value weight may come from another font than the plain text beside it, with another baseline.
#[test]
fn the_columns_of_a_row_stand_on_one_baseline() {
    let mut typing = typing();
    typing.text("/fade {surface.ti");
    let list = typing.window.cover().unwrap();
    let picture = typing.window.picture(2.0);
    let wide = typing.window.size().width as usize * 2;
    let [left, top] = [list.x, list.y + 1.0].map(|at| (at * 2.0) as usize);
    let level = |x: usize, y: usize| picture[(y * wide + x) * 4 + 1];
    // The lowest row of pixels that holds a letter, in the columns from `x`: `surface.tilt`, then `Tilt`.
    let ground = level(left + 6, top + 4);
    let inked = |x: usize| {
        (top + 4..top + 36)
            .rev()
            .find(|y| level(x, *y).abs_diff(ground) > 90)
    };
    let mut words: Vec<Vec<usize>> = vec![vec![]];
    let mut blank = 0;
    for x in left + 8..left + list.width as usize * 2 - 8 {
        match inked(x) {
            Some(y) => {
                if blank > 14 && !words.last().unwrap().is_empty() {
                    words.push(vec![]);
                }
                blank = 0;
                words.last_mut().unwrap().push(y);
            }
            None => blank += 1,
        }
    }
    let lowest: Vec<_> = words
        .iter()
        .map(|word| *word.iter().max().unwrap())
        .collect();
    assert!(lowest.len() >= 3, "{lowest:?}");
    assert!(lowest[0].abs_diff(lowest[1]) <= 1, "{lowest:?}");
}

/// Two Surfaces on the track, as the reference names them: both have `opacity`.
pub(crate) fn layers(project: &mut Project) {
    named_layers(project, ["Layer A", "Layer B"]);
}

fn twins(project: &mut Project) {
    named_layers(project, ["Layer", "Layer"]);
}

fn named_layers(project: &mut Project, names: [&str; 2]) {
    let opacity = |at| parameter("opacity", "Opacity", vec![number("v", [0.0, 1.0], at)]);
    let blend = options(&["normal", "screen", "1/4"], "screen");
    let first = vec![opacity(0.8), parameter("blend", "Blend", vec![blend])];
    let gain = parameter("gain", "Gain", vec![number("v", [0.0, 1.0], 0.5)]);
    let second = vec![opacity(0.25), gain];
    let track = &mut project.tracks[0];
    let next = qtable_engine::model::DeviceId(track.devices[0].id.0 + 1_000);
    let new = qtable_engine::model::NewDevice::Surface;
    track
        .devices
        .push(new.build(next, &mut project.definitions));
    for (at, (name, keys)) in names.into_iter().zip([first, second]).enumerate() {
        let device = &mut track.devices[at];
        device.name = name.into();
        device.kind.surface_mut().unwrap().variables.clear();
        let id = device.id;
        let mut view = track
            .surface_view_mut(&mut project.definitions, id)
            .unwrap();
        view.definition_mut().parameters = keys;
    }
}

#[test]
fn a_key_two_surfaces_have_goes_in_naming_its_own_in_every_place() {
    for (place, open) in PLACES {
        let mut typing = open(layers);
        typing.text("/mix {surface.");
        let one = typing.window.cover().unwrap().height;
        // Two headings and four rows, no foot.
        assert!((one - 6.0 * 20.0).abs() < 8.0, "{place}: {one}");
        assert_eq!(
            typing.lit().as_deref(),
            Some("surface(\"Layer A\").opacity")
        );
        typing.named(Named::ArrowDown);
        assert_eq!(typing.lit().as_deref(), Some("surface.blend"), "{place}");
        // The keys pass over the heading.
        typing.named(Named::ArrowDown);
        let [said, example] = texts(&typing);
        assert_eq!(
            said,
            "Opacity on Layer B, a Float. Reads the value in force at the hit's beat; now 0.25. \
             Layer A has this key too, so each row writes the form that names its Surface."
        );
        assert_eq!(example, "{surface(\"Layer B\").opacity}");
        typing.named(Named::Enter);
        assert_eq!(
            typing.line(),
            "/mix {surface(\"Layer B\").opacity",
            "{place}"
        );
        typing.text(" + surface.ga");
        typing.named(Named::Enter);
        typing.text("}");
        typing.named(Named::Enter);
        let whole = "/mix {surface(\"Layer B\").opacity + surface.gain}";
        assert_eq!(typing.committed(), whole, "{place}");
    }
}

#[test]
fn a_surfaces_name_completes_and_offers_its_own_keys() {
    let mut typing = message_field(layers);
    typing.text("/mix {surface(\"");
    assert_eq!(typing.lit().as_deref(), Some("Layer A"));
    typing.named(Named::ArrowDown);
    typing.named(Named::Enter);
    assert_eq!(typing.draft(), Some("/mix {surface(\"Layer B\")."));
    assert_eq!(
        typing.lit().as_deref(),
        Some("surface(\"Layer B\").opacity")
    );
    typing.named(Named::ArrowDown);
    typing.named(Named::Enter);
    assert_eq!(typing.draft(), Some("/mix {surface(\"Layer B\").gain"));
}

#[test]
fn a_click_on_a_heading_or_on_a_key_nothing_tells_apart_takes_nothing() {
    let mut typing = message_field(twins);
    typing.text("/mix {surface.");
    // The first that can be taken is lit.
    assert_eq!(typing.lit().as_deref(), Some("surface.blend"));
    let list = typing.window.cover().unwrap();
    for unavailable in [0, 1, 3, 4] {
        typing.window.click(row(list, unavailable));
        assert_eq!(typing.draft(), Some("/mix {surface."), "{unavailable}");
        assert!(typing.is_open(), "{unavailable}");
    }
    // The press lit it, so the Info View says why.
    let [said, _] = texts(&typing);
    assert_eq!(
        said,
        "Two Surfaces on this track have it, and nothing tells them apart. To type it, rename one: Layer."
    );
    typing.window.click(row(list, 5));
    assert_eq!(typing.draft(), Some("/mix {surface.gain"));
}

#[test]
fn an_option_that_would_read_as_something_else_goes_in_quoted() {
    for (place, open) in PLACES {
        let mut typing = open(layers);
        typing.text("surface.blend = ");
        typing.times(Named::ArrowDown, 2);
        typing.named(Named::Enter);
        assert!(!typing.is_open(), "{place}");
        assert_eq!(typing.line(), "surface.blend = \"1/4\"", "{place}");
        typing.named(Named::Enter);
        assert_eq!(typing.committed(), "surface.blend = \"1/4\"", "{place}");
    }
}

thread_local! {
    /// How often the names on offer were worked out.
    pub(super) static ASKED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[test]
fn a_closed_list_works_nothing_out() {
    let mut typing = typing();
    typing.text("/fade {surface.");
    typing.named(Named::Escape);
    let asked = ASKED.get();
    assert!(asked > 0);
    // Each event draws the window again, and moves the caret or the pointer.
    typing.times(Named::ArrowLeft, 3);
    typing.times(Named::ArrowRight, 2);
    for position in [typing.face().center(), Point::new(300.0, 300.0)] {
        typing.window.cursor = position;
        let moved = mouse::Event::CursorMoved { position };
        typing.window.event(Event::Mouse(moved));
    }
    assert_eq!(ASKED.get(), asked);
    // An edit asks once.
    typing.text("t");
    assert_eq!(ASKED.get(), asked + 1);
}

#[test]
fn a_surface_of_thousands_of_parameters_answers_a_key_quickly() {
    let mut typing = message_field(|project| {
        let track = &mut project.tracks[0];
        let id = track.devices[0].id;
        let mut view = track
            .surface_view_mut(&mut project.definitions, id)
            .unwrap();
        let many = (0..2_000).map(|n| {
            let keys = vec![number("v", [0.0, 1.0], 0.5)];
            parameter(&format!("key-{n}"), &format!("Key {n}"), keys)
        });
        view.definition_mut().parameters = many.collect();
    });
    typing.text("/fade {surface.");
    typing.named(Named::Escape);
    let time = |typing: &mut Typing, act: fn(&mut Typing)| {
        let begun = std::time::Instant::now();
        act(typing);
        begun.elapsed()
    };
    let closed = time(&mut typing, |typing| typing.named(Named::Home));
    typing.named(Named::End);
    let first = time(&mut typing, |typing| typing.text("k"));
    assert!(typing.is_open());
    let next = time(&mut typing, |typing| typing.text("e"));
    let down = time(&mut typing, |typing| typing.named(Named::ArrowDown));
    // It takes a few milliseconds more than the window does without it, with nothing optimised: a bound far
    // above that, for a busy machine.
    for (what, took) in [("first", first), ("next", next), ("down", down)] {
        let more = took.saturating_sub(closed).as_millis();
        assert!(more < 500, "{what}: {took:?}, and {closed:?} while closed");
    }
}

#[test]
fn a_stray_brace_is_refused_with_advice_for_a_message_in_every_place() {
    for (place, open) in PLACES {
        let mut typing = open(|_| {});
        typing.text("/a}b 1");
        typing.named(Named::Enter);
        assert_eq!(typing.line(), "/a}b 1", "{place}: it stays to be mended");
        let said = typing.window.app.status.message().unwrap_or_default();
        let advice =
            "a '}' closes no expression; braces in a message hold an expression: {pick(0..48)}";
        assert!(said.ends_with(advice), "{place}: {said}");
    }
}
