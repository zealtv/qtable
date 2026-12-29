use super::*;
use crate::control::{LIVE_DARK, State as ControlState, widgets};
use crate::control_focus::{ControlOwner, View};
use crate::device_chain::typing_tests::{Window, surface};
use crate::drafts::ControlId;
use crate::messages::Message;
use iced::advanced::clipboard;
use iced::event::Status;
use iced::keyboard::Modifiers;
use iced::{Point, mouse::Button};
use iced_runtime::UserInterface;
use iced_runtime::user_interface::Cache;
use qtable_engine::model::Control as Shown;

/// One dropdown, `above` px down a small window, run by iced's own runtime.
struct Host {
    options: Vec<u32>,
    selected: Option<u32>,
    size: Size,
    above: f32,
    cache: Cache,
    renderer: Renderer,
    cursor: Point,
    chosen: Vec<u32>,
    owner: u64,
    width: f32,
    extras: Vec<Extra>,
    live: bool,
    left: f32,
}

const WIDTH: f32 = 80.0;

impl Host {
    fn new(count: u32, selected: Option<u32>, size: Size, above: f32) -> Self {
        Self {
            options: (0..count).collect(),
            selected,
            size,
            above,
            cache: Cache::new(),
            renderer: crate::grid::test_renderer(),
            cursor: Point::new(WIDTH / 2.0, above + 5.0),
            chosen: vec![],
            owner: 0,
            width: WIDTH,
            extras: vec![],
            live: false,
            left: 0.0,
        }
    }

    fn ui<R>(
        &mut self,
        then: impl FnOnce(
            &mut UserInterface<'_, u32, Theme, Renderer>,
            &mut Renderer,
            &mut Vec<u32>,
        ) -> R,
    ) -> R {
        let looks = widgets::Looks::of(
            &crate::control::Dropdown,
            &LIVE_DARK,
            ControlState::default(),
        );
        let picker = widgets::picker(looks, self.options.clone(), self.selected, |n| n)
            .width(self.width)
            .extras(self.extras.clone())
            .left(self.left)
            .owner(self.owner);
        let picker = if self.live { picker.live() } else { picker };
        let picker = iced::widget::row![iced::widget::Space::new().width(self.left), picker];
        let root = iced::widget::column![iced::widget::Space::new().height(self.above), picker];
        let cache = std::mem::take(&mut self.cache);
        let mut ui = UserInterface::build(root, self.size, cache, &mut self.renderer);
        let result = then(&mut ui, &mut self.renderer, &mut self.chosen);
        self.cache = ui.into_cache();
        result
    }

    /// Delivers `events` in one batch, and says which were taken.
    fn events(&mut self, events: &[Event]) -> Vec<Status> {
        let cursor = mouse::Cursor::Available(self.cursor);
        self.ui(|ui, renderer, chosen| {
            ui.update(events, cursor, renderer, &mut clipboard::Null, chosen)
                .1
        })
    }

    fn key(&mut self, name: Named) -> Status {
        self.events(&[press(Key::Named(name), Modifiers::NONE)])[0]
    }

    fn click(&mut self, at: Point) -> Status {
        self.cursor = at;
        self.events(&[Event::Mouse(mouse::Event::ButtonPressed(Button::Left))])[0]
    }

    fn open(&mut self) {
        let face = Point::new(WIDTH / 2.0, self.above + 5.0);
        assert_eq!(self.click(face), Status::Captured);
        assert!(self.is_open());
    }

    /// An open list takes a plain key it has no use for.
    fn is_open(&mut self) -> bool {
        self.key(Named::F20) == Status::Captured
    }
}

fn press(key: Key, modifiers: Modifiers) -> Event {
    Event::Keyboard(keyboard::Event::KeyPressed {
        key: key.clone(),
        modified_key: key,
        physical_key: keyboard::key::Physical::Unidentified(
            keyboard::key::NativeCode::Unidentified,
        ),
        location: keyboard::Location::Standard,
        modifiers,
        text: None,
        repeat: false,
    })
}

const ROOMY: Size = Size::new(200.0, 400.0);

#[test]
fn up_and_down_step_from_the_chosen_option_and_stop_at_the_ends() {
    use Named::{ArrowDown, ArrowUp};
    for (selected, keys, lands) in [
        (Some(2), &[ArrowDown][..], 3),
        (Some(2), &[ArrowUp], 1),
        (Some(2), &[ArrowDown; 9], 4),
        (Some(2), &[ArrowUp; 9], 0),
        (Some(2), &[], 2),
        (None, &[ArrowDown], 0),
        (None, &[ArrowUp], 4),
    ] {
        let mut host = Host::new(5, selected, ROOMY, 0.0);
        host.open();
        for key in keys {
            assert_eq!(host.key(*key), Status::Captured);
        }
        assert_eq!(host.chosen, [], "stepping chooses nothing");
        assert_eq!(host.key(Named::Enter), Status::Captured);
        assert_eq!(host.chosen, [lands], "{selected:?} {keys:?}");
        assert!(!host.is_open());
    }
    // With nothing highlighted Return has nothing to choose, and the list stays.
    let mut host = Host::new(5, None, ROOMY, 0.0);
    host.open();
    host.key(Named::Enter);
    assert_eq!(host.chosen, []);
    assert!(host.is_open());
}

#[test]
fn escape_or_a_press_elsewhere_closes_and_chooses_nothing() {
    for escape in [true, false] {
        let mut host = Host::new(5, Some(2), ROOMY, 0.0);
        host.open();
        host.key(Named::ArrowDown);
        let taken = if escape {
            host.key(Named::Escape)
        } else {
            host.click(Point::new(190.0, 390.0))
        };
        assert_eq!(taken, Status::Captured);
        assert!(!host.is_open());
        assert_eq!(host.chosen, []);
        // It opens on the chosen option again, not where the keyboard left off.
        host.open();
        host.key(Named::Enter);
        assert_eq!(host.chosen, [2]);
    }
    // The face closes it as it opened it.
    let mut host = Host::new(5, Some(2), ROOMY, 0.0);
    host.open();
    host.click(Point::new(WIDTH / 2.0, 5.0));
    assert!(!host.is_open());
}

#[test]
fn chords_and_releases_pass_and_a_closed_list_takes_no_key() {
    let mut host = Host::new(5, Some(2), ROOMY, 0.0);
    let z = || Key::Character("z".into());
    assert_eq!(host.key(Named::ArrowDown), Status::Ignored);
    host.open();
    for modifiers in [Modifiers::LOGO, Modifiers::CTRL, Modifiers::ALT] {
        assert_eq!(host.events(&[press(z(), modifiers)]), [Status::Ignored]);
    }
    for modifiers in [Modifiers::NONE, Modifiers::SHIFT] {
        assert_eq!(host.events(&[press(z(), modifiers)]), [Status::Captured]);
    }
    let Event::Keyboard(keyboard::Event::KeyPressed {
        key,
        modified_key,
        physical_key,
        location,
        modifiers,
        ..
    }) = press(z(), Modifiers::NONE)
    else {
        unreachable!()
    };
    let release = Event::Keyboard(keyboard::Event::KeyReleased {
        key,
        modified_key,
        physical_key,
        location,
        modifiers,
    });
    assert_eq!(host.events(&[release]), [Status::Ignored]);
    // Keys that arrive together with the one that closes it are the window's.
    let batch =
        [Named::Escape, Named::ArrowDown].map(|key| press(Key::Named(key), Modifiers::NONE));
    assert_eq!(host.events(&batch), [Status::Captured, Status::Ignored]);
}

/// A list longer than the window scrolls each stepped-to row into sight, above the face when the
/// face stands at the window's foot.
#[test]
fn a_long_list_keeps_the_stepped_to_row_in_sight_wherever_it_opens() {
    let size = Size::new(200.0, 200.0);
    for above in [0.0, 176.0] {
        let mut host = Host::new(60, Some(28), size, above);
        host.open();
        host.key(Named::ArrowDown);
        host.key(Named::ArrowDown);
        // The middle of the list, below the face or above it.
        let middle = Point::new(WIDTH / 2.0, if above == 0.0 { 110.0 } else { 88.0 });
        assert_eq!(host.click(middle), Status::Captured);
        assert_eq!(host.chosen, [30], "the row in the middle, {above}");

        host.open();
        for _ in 0..40 {
            host.key(Named::ArrowDown);
        }
        let last = Point::new(WIDTH / 2.0, if above == 0.0 { 195.0 } else { 172.0 });
        host.click(last);
        assert_eq!(host.chosen, [30, 59], "the row at the end, {above}");
    }
}

#[test]
fn the_pointer_and_the_keyboard_move_one_highlight() {
    let row = |n: u32| Point::new(WIDTH / 2.0, 30.0 + 20.0 * n as f32);
    let mut host = Host::new(8, Some(0), ROOMY, 0.0);
    host.open();
    host.cursor = row(3);
    host.events(&[Event::Mouse(mouse::Event::CursorMoved { position: row(3) })]);
    host.key(Named::Enter);
    let pointed = host.chosen[0];
    assert!(pointed > 1, "the pointer's row");
    host.open();
    host.cursor = row(3);
    host.events(&[Event::Mouse(mouse::Event::CursorMoved { position: row(3) })]);
    host.key(Named::ArrowDown);
    host.key(Named::ArrowDown);
    // The pointer has not moved since, and a press is still the row's under it.
    host.click(row(3));
    assert_eq!(host.chosen, [pointed, pointed]);
}

#[test]
fn a_narrow_boxs_list_is_as_wide_as_its_longest_word() {
    let mut host = Host::new(0, None, ROOMY, 0.0);
    host.options = vec![1, 4_000_000_000];
    host.width = 30.0;
    host.cursor = Point::new(10.0, 5.0);
    host.click(host.cursor);
    assert!(host.is_open());
    // Past the box, over the first row's end.
    host.click(Point::new(50.0, 30.0));
    assert_eq!(host.chosen, [1]);
}

/// Five rows in two blocks: the third dimmed with a note, a rule above the fourth.
fn blocks(selected: u32) -> Host {
    let mut host = Host::new(5, Some(selected), ROOMY, 0.0);
    host.extras = vec![Extra::default(); 5];
    host.extras[2].disabled = true;
    host.extras[2].note = Some("no room".into());
    host.extras[3].rule = true;
    host.open();
    host
}

#[test]
fn the_arrows_pass_a_dimmed_row_and_the_pointer_chooses_neither_it_nor_a_rule() {
    use Named::{ArrowDown, ArrowUp, Enter};
    for (from, key, lands) in [(1, ArrowDown, 3), (3, ArrowUp, 1)] {
        let mut host = blocks(from);
        host.key(key);
        host.key(Enter);
        assert_eq!(host.chosen, [lands], "{from} {key:?}");
    }
    // The face is 20 px high, a row 20 and the rule's own room 9.
    let (dimmed, rule, after) = (70.0, 84.0, 99.0);
    let mut host = blocks(1);
    for y in [dimmed, rule] {
        assert_eq!(host.click(Point::new(10.0, y)), Status::Captured);
        assert!(host.is_open(), "{y}");
        assert_eq!(host.chosen, []);
    }
    // Nothing is lit under a pointer on the dimmed row, so Return chooses nothing.
    let position = Point::new(10.0, dimmed);
    host.cursor = position;
    host.events(&[Event::Mouse(mouse::Event::CursorMoved { position })]);
    host.key(Enter);
    assert_eq!(host.chosen, []);
    host.click(Point::new(10.0, after));
    assert_eq!(host.chosen, [3]);
}

#[test]
fn a_list_is_wide_enough_for_its_notes() {
    let at = Point::new(100.0, 30.0);
    for (note, chosen) in [(None, &[][..]), (Some("no room: 16 values at most"), &[0])] {
        let mut host = Host::new(2, None, ROOMY, 0.0);
        host.extras = vec![
            Extra {
                note: note.map(Into::into),
                ..Extra::default()
            };
            2
        ];
        host.open();
        host.click(at);
        assert_eq!(host.chosen, chosen, "{note:?}");
    }
}

/// An open list whose options come and go by themselves, of these to begin with.
fn live(options: &[u32]) -> Host {
    let mut host = Host::new(0, None, ROOMY, 0.0);
    host.live = true;
    host.options = options.to_vec();
    host.open();
    host
}

impl Host {
    /// Moves the pointer to a row of a list whose rows have notes, or off the list.
    fn point(&mut self, row: Option<usize>) {
        let y = row.map_or(390.0, |row| 25.0 + 20.0 * row as f32);
        let position = Point::new(10.0, y);
        self.cursor = position;
        self.events(&[Event::Mouse(mouse::Event::CursorMoved { position })]);
    }

    /// With a note on every row, which makes each 20 px high.
    fn noted(mut self, note: &str) -> Self {
        self.note(note);
        self
    }

    fn note(&mut self, note: &str) {
        let extra = Extra {
            note: Some(note.to_owned().into()),
            ..Extra::default()
        };
        self.extras = vec![extra; self.options.len()];
    }
}

#[test]
fn a_live_list_keeps_its_rows_in_place_while_its_options_change_order_and_notes() {
    let mut host = live(&[10, 20, 30]).noted("1");
    host.point(Some(1));
    // What came last is first now, one is new, and the notes read otherwise.
    host.options = vec![40, 30, 20, 10];
    host.note("2.5 a longer note");
    assert!(host.is_open());
    host.click(Point::new(10.0, 45.0));
    assert_eq!(host.chosen, [20], "the row under the pointer");
}

#[test]
fn a_live_list_takes_new_options_at_its_end_only_while_no_row_is_lit() {
    let mut host = live(&[10, 20]).noted("1");
    host.point(Some(0));
    host.options = vec![30, 10, 20];
    host.note("1");
    assert!(host.is_open());
    assert_eq!(host.click(Point::new(10.0, 65.0)), Status::Captured);
    assert_eq!(
        host.chosen,
        [],
        "a press where the third would stand only closes"
    );

    let mut host = live(&[10, 20]).noted("1");
    host.options = vec![30, 10, 20];
    host.note("1");
    host.point(None);
    host.click(Point::new(10.0, 65.0));
    assert_eq!(host.chosen, [30]);
}

#[test]
fn an_option_that_goes_from_a_live_list_is_dimmed_under_the_pointer_and_leaves_otherwise() {
    let mut host = live(&[10, 20]).noted("1");
    host.point(Some(0));
    host.options = vec![20];
    host.note("1");
    host.click(Point::new(10.0, 25.0));
    assert_eq!(host.chosen, []);
    assert!(host.is_open());
    host.click(Point::new(10.0, 45.0));
    assert_eq!(host.chosen, [20], "the other kept its place");

    let mut host = live(&[10, 20]).noted("1");
    host.options = vec![20];
    host.note("1");
    host.point(None);
    host.click(Point::new(10.0, 25.0));
    assert_eq!(host.chosen, [20]);
}

#[test]
fn a_live_list_closes_when_another_control_stands_in_its_place() {
    let mut host = live(&[10, 20]);
    host.owner = 1;
    assert!(!host.is_open());
}

#[test]
fn a_list_can_begin_left_of_its_face() {
    let mut host = Host::new(3, None, ROOMY, 0.0);
    host.left = 60.0;
    host.width = 14.0;
    host.cursor = Point::new(65.0, 5.0);
    host.click(Point::new(65.0, 5.0));
    assert!(host.is_open());
    // The second row, under what stands to the left of the face.
    host.click(Point::new(3.0, 45.0));
    assert_eq!(host.chosen, [1]);
}

#[test]
fn a_list_closes_when_its_control_changes_under_it() {
    let changes: [fn(&mut Host); 5] = [
        // A row that can't be chosen any more.
        |host| {
            host.extras = vec![
                Extra {
                    disabled: true,
                    ..Extra::default()
                };
                5
            ]
        },
        // Another control in its place, with the same options and the same one chosen.
        |host| host.owner = 1,
        |host| host.options.truncate(3),
        |host| host.selected = Some(4),
        |host| host.options[1] = 77,
    ];
    for change in changes {
        let mut host = Host::new(5, Some(2), ROOMY, 0.0);
        host.open();
        host.key(Named::ArrowDown);
        change(&mut host);
        assert_eq!(host.key(Named::Enter), Status::Ignored);
        assert_eq!(host.chosen, []);
    }
}

fn quantisation() -> ControlId {
    ControlId::action(View::ControlBar, "global-quantisation", ControlOwner::Song)
}

/// Opens the dropdown and moves the pointer off its face, so nothing but the list shows: no tooltip.
fn open(window: &mut Window, control: ControlId) {
    let face = window.bounds(control);
    window.click(face.center());
    window.cursor = Point::ORIGIN;
    let position = window.cursor;
    window.event(Event::Mouse(mouse::Event::CursorMoved { position }));
    assert!(window.covered(), "{control:?} opened");
}

#[test]
fn nothing_behind_an_open_dropdown_hears_the_keyboard() {
    let mut face = surface(Shown::NumberBox, true);
    let before = face.value();
    let number = face.control();
    let window = &mut face.window;
    let at = window.bounds(number).center();
    window.click(at);
    assert!(window.app.control_focus.has(number));
    open(window, quantisation());
    // Some choosers don't take the selection: the number box behind them still has it.
    window.app.control_focus.claim(number);
    let (revision, focus) = (window.app.project_revision(), window.app.focus);
    let selection = window.app.selection.clip;
    window.type_text("5-.b ");
    for key in [
        Named::Space,
        Named::ArrowUp,
        Named::ArrowDown,
        Named::ArrowLeft,
        Named::Tab,
        Named::Delete,
    ] {
        window.key(Key::Named(key));
    }
    assert!(window.covered(), "still open");
    window.key(Key::Named(Named::Escape));
    assert!(!window.app.snapshot.playing);
    assert!(window.app.pending_field.is_none());
    assert_eq!(window.app.project_revision(), revision);
    assert_eq!(window.app.focus, focus);
    assert_eq!(window.app.selection.clip, selection);
    assert!(window.app.control_focus.has(number), "Tab went nowhere");
    // Closed, the keys are the window's again.
    window.type_text("7");
    window.key(Key::Named(Named::Enter));
    assert_eq!(face.value(), 7.0);
    assert_ne!(before, 7.0);
}

#[test]
fn a_dropdown_in_the_window_is_set_by_keyboard_alone_once_open() {
    use qtable_engine::model::GlobalQuantisation;
    let mut window = surface(Shown::NumberBox, true).window;
    let choices = GlobalQuantisation::CHOICES;
    let now = |window: &Window| {
        let set = window.app.project().global_quantisation;
        choices.iter().position(|choice| *choice == set).unwrap()
    };
    let start = now(&window);
    open(&mut window, quantisation());
    window.key(Key::Named(Named::ArrowDown));
    assert_eq!(now(&window), start);
    window.key(Key::Named(Named::Enter));
    assert_eq!(now(&window), start + 1);
    // ⌘Z passes to the window, and the list closes as its option changes.
    open(&mut window, quantisation());
    window.chord(Key::Character("z".into()), Modifiers::COMMAND);
    assert_eq!(now(&window), start);
    window.key(Key::Named(Named::ArrowDown));
    window.key(Key::Named(Named::Enter));
    assert_eq!(now(&window), start);
}

/// An undo passes an open list by, and what it governs can be another clip then, or none, with the options
/// just as they were. So it closes the list, as it closes a menu.
#[test]
fn an_undo_leaves_no_list_open_in_the_clip_editor() {
    use qtable_engine::edit::ProjectEdit;
    use qtable_engine::engine::Command;
    for step in ["a clip pasted over it", "the clip made", "the tempo"] {
        let window = surface(Shown::NumberBox, true).window;
        let mut window = window.sized(Size::new(1600.0, 1000.0));
        let track = window.app.project().tracks[0].id;
        let select = crate::grid::Action::Select(track, 0);
        let _ = crate::update::update(&mut window.app, Message::Grid(select));
        let create = Message::Edit(crate::messages::EditMessage::CreateSelectedClip);
        let _ = crate::update::update(&mut window.app, create);
        let copy = window.app.project().clip(track, 0).unwrap().clone();
        // Each an undo step of its own, as a message in the same gesture would not be.
        let next = match step {
            "a clip pasted over it" => Some(Command::Edit(ProjectEdit::PasteClip {
                track,
                slot: 0,
                clip: Box::new(copy),
                carried: vec![],
            })),
            "the tempo" => Some(Command::SetTempo(99.0)),
            _ => None,
        };
        if let Some(next) = next {
            window.app.engine.execute(next).unwrap();
        }
        let clip = |window: &Window| window.app.project().clip(track, 0).map(|clip| clip.id);
        let shown = clip(&window);
        crate::detail_switch::focus(&mut window.app, crate::detail_switch::View::Clip);
        let owner = ControlOwner::ClipSlot(track, 0);
        open(
            &mut window,
            ControlId::action(View::Clip, "follow-a", owner),
        );
        window.chord(Key::Character("z".into()), Modifiers::COMMAND);
        assert_eq!(
            clip(&window) == shown,
            step == "the tempo",
            "undoing {step}"
        );
        assert!(!window.covered(), "undoing {step}: the list closes");
        let content = window.app.engine.content_id();
        window.key(Key::Named(Named::ArrowDown));
        window.key(Key::Named(Named::Enter));
        assert_eq!(window.app.engine.content_id(), content, "undoing {step}");
    }
}

/// Another set can hold a clip in the same slot with the same choice.
#[test]
fn a_set_that_is_opened_leaves_no_list_open() {
    let mut window = surface(Shown::NumberBox, true).window;
    open(&mut window, quantisation());
    window.app.reset_for_project();
    assert!(!window.covered());
}

#[test]
fn escape_closes_a_dropdown_before_the_settings_pane_it_is_in() {
    let mut window = surface(Shown::NumberBox, true).window;
    let tab = crate::settings_pane::Tab::Display;
    let pane = crate::overlay::Overlay::Settings(tab);
    window.app.open_overlay(pane.clone());
    let meter = ControlId::action(View::Settings, "settings-meter", ControlOwner::Song);
    open(&mut window, meter);
    window.key(Key::Named(Named::Escape));
    assert_eq!(window.app.overlay, Some(pane));
    window.key(Key::Named(Named::Escape));
    assert_eq!(window.app.overlay, None);
}

/// Key Map Mode learns whichever key it hears next, unless a dropdown is open.
#[test]
fn a_map_mode_dropdown_takes_its_keys_before_they_are_learnt() {
    use crate::drafts::DraftKey;
    use crate::map_mode::{Action, Cell, mapped_app};
    use qtable_engine::edit::{MappingEdit, ProjectEdit};
    use qtable_engine::model::{KeySource, Source};
    let mut app = mapped_app();
    let control = app.project().mappings[0].control.clone();
    let source = Source::Key(KeySource {
        key: qtable_engine::model::KeyName("a".into()),
    });
    let edit = ProjectEdit::EditMapping(MappingEdit::Add {
        source: source.clone(),
        control: control.clone(),
        min: 0.0,
        max: 1.0,
    });
    let edit = qtable_engine::engine::Command::Edit(edit);
    app.engine.execute(edit).unwrap();
    let mut window = Window::new(app);
    let _ = crate::update::update(&mut window.app, Message::Map(Action::ToggleKey));
    let row = |window: &Window| {
        let rows = &window.app.project().mappings;
        rows.iter().find(|row| row.source == source).cloned()
    };
    let before = row(&window).unwrap();
    window.app.map_mode.selected_row = Some(before.id);
    let mode = ControlId::field_action(
        View::Mappings,
        DraftKey::Mapping(before.id, Cell::Mode),
        "mode",
    );
    open(&mut window, mode);
    window.app.map_mode.selected_control = Some(control);
    let learnt = |window: &Window| {
        let k = Source::Key(KeySource {
            key: qtable_engine::model::KeyName("k".into()),
        });
        let rows = &window.app.project().mappings;
        rows.iter().any(|row| row.source == k)
    };
    window.type_text("k");
    assert!(!learnt(&window));
    let step = |window: &mut Window, key| {
        window.key(Key::Named(key));
        window.key(Key::Named(Named::Enter));
        row(window).expect("its key is not learnt again").mode
    };
    let down = step(&mut window, Named::ArrowDown);
    open(&mut window, mode);
    let up = step(&mut window, Named::ArrowUp);
    assert_ne!(down, up, "the keys set the mode");
    // With no dropdown open, the same key is learnt.
    window.app.map_mode.selected_control = Some(before.control.clone());
    window.type_text("k");
    assert!(learnt(&window));
}

/// Should a kept press never reach the app, it is forgotten in time.
#[test]
fn a_kept_press_the_app_never_hears_of_swallows_no_later_one() {
    let mut window = surface(Shown::NumberBox, true).window;
    let mut host = Host::new(5, Some(2), ROOMY, 0.0);
    host.open();
    host.key(Named::ArrowDown);
    host.key(Named::Escape);
    let heard = |window: &mut Window, key: Named, ignored| {
        let message = Message::KeyPressed {
            key: Key::Named(key),
            modifiers: Modifiers::NONE,
            repeat: false,
            ignored,
        };
        let _ = crate::update::update(&mut window.app, message);
    };
    let pane = crate::overlay::Overlay::Settings(crate::settings_pane::Tab::Display);
    window.app.open_overlay(pane.clone());
    // Until then, an Escape something took is thought to be the list's.
    heard(&mut window, Named::Escape, false);
    assert_eq!(window.app.overlay, Some(pane));
    host.open();
    host.key(Named::Escape);
    window.rest();
    heard(&mut window, Named::Escape, false);
    assert_eq!(window.app.overlay, None);
}

/// The app counts kept presses as it hears them, so each must come as a plain press.
#[test]
fn a_kept_press_reaches_the_app_as_a_key_press_and_nothing_else() {
    let characters = ["/", "?", "b", "5", " "].map(|c| Key::Character(c.into()));
    let named = [Named::Escape, Named::Tab, Named::Enter, Named::Space].map(Key::Named);
    for key in characters.into_iter().chain(named) {
        for modifiers in [Modifiers::NONE, Modifiers::SHIFT] {
            let message = crate::window_event(press(key.clone(), modifiers), Status::Captured);
            assert!(
                matches!(message, Some(Message::KeyPressed { ignored: false, .. })),
                "{key:?} {modifiers:?}"
            );
        }
    }
}
