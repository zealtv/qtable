//! Tab through a hit's argument boxes, with real focused fields: clicks and keys reach the
//! strip's widgets, and the app's own update and its tasks run.
use crate::app::App;
use crate::inspector::event_editor;
use crate::inspector::event_editor::ClipKey;
use crate::messages::Message as Root;
use iced::advanced::widget::{Id, Operation, Tree, operation::Focusable};
use iced::advanced::{Layout, Shell, layout};
use iced::keyboard::{self, Key, Modifiers, key::Named};
use iced::{Event, Point, Rectangle, Size, mouse};
use qtable_engine::model::TrackId;

const SIZE: Size = Size::new(1800.0, 1000.0);

/// A track of one Surface whose first hit takes seven arguments (an Int, a Float, a String, a
/// Bool, an Int, a Float, a String): five boxes and a toggle.
fn arguments_app() -> App {
    let project = qtable_engine::file::load(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/hit-arguments.ron"),
    )
    .unwrap();
    app_of(project)
}

/// The path-variable example, whose first hit takes two Int arguments: a Path box, then two.
fn path_app() -> App {
    use qtable_engine::model::{FieldKey, FieldType, OscArgument};
    let mut project =
        qtable_engine::file::load(std::path::Path::new("../../examples/path-variable.qtable"))
            .unwrap();
    let definition = project.tracks[0].devices[0]
        .kind
        .surface()
        .unwrap()
        .definition;
    let event = &mut project.definitions.get_mut(definition).unwrap().events[0];
    for key in ["a", "b"] {
        event.fields.push(qtable_engine::model::FieldDef::new(
            FieldKey(key.into()),
            FieldType::Int,
            false,
        ));
    }
    for slot in &mut project.tracks[0].slots {
        for event in slot.clip.iter_mut().flat_map(|clip| clip.events.iter_mut()) {
            event.arguments = vec![OscArgument::Int(1), OscArgument::Int(2)];
        }
    }
    app_of(project)
}

fn app_of(project: qtable_engine::model::Project) -> App {
    let engine = qtable_engine::engine::Engine::new(project).unwrap();
    let mut app = App::new(engine, "120".into(), None);
    app.chrome.detail_open = true;
    app.selection.inspector_tab = crate::inspector_panel::Tab::Clip;
    let track = app.project().tracks[0].id;
    app.selection.clip = Some(crate::grid::Selection { track, slot: 0 });
    app.focus = crate::focus::Focus::Detail;
    event_editor::reconcile(&mut app);
    let clip = app.project().clip(track, 0).unwrap().clone();
    let key = ClipKey {
        track,
        slot: 0,
        id: clip.id,
        epoch: app.clip_view.editor.epoch,
    };
    app.clip_view.editor.select_hit(&clip, key, Some(0));
    app
}

/// A focusable widget as an operation sees it.
#[derive(Debug, Clone)]
struct Seen {
    id: Option<Id>,
    bounds: Rectangle,
    focused: bool,
}
struct Survey(Vec<Seen>);
impl Operation for Survey {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }
    fn focusable(&mut self, id: Option<&Id>, bounds: Rectangle, state: &mut dyn Focusable) {
        self.0.push(Seen {
            id: id.cloned(),
            bounds,
            focused: state.is_focused(),
        });
    }
}

/// The hit's strip, kept across events like a window's widget tree.
#[derive(Default)]
struct Strip {
    tree: Option<Tree>,
}
impl Strip {
    fn with<R>(
        &mut self,
        app: &App,
        run: impl FnOnce(&mut iced::Element<'_, Root>, &mut Tree, &layout::Node) -> R,
    ) -> R {
        let renderer = crate::grid::test_renderer();
        let mut element = crate::view::view(app);
        let tree = self.tree.get_or_insert_with(|| Tree::new(&element));
        tree.diff(&element);
        let node =
            element
                .as_widget_mut()
                .layout(tree, &renderer, &layout::Limits::new(Size::ZERO, SIZE));
        run(&mut element, tree, &node)
    }

    fn survey(&mut self, app: &App) -> Vec<Seen> {
        let renderer = crate::grid::test_renderer();
        self.with(app, |element, tree, node| {
            let mut survey = Survey(Vec::new());
            element
                .as_widget_mut()
                .operate(tree, Layout::new(node), &renderer, &mut survey);
            survey.0
        })
    }

    fn event(&mut self, app: &mut App, event: Event, point: Point) {
        let renderer = crate::grid::test_renderer();
        let (messages, captured) = self.with(app, |element, tree, node| {
            let mut messages = Vec::new();
            let mut shell = Shell::new(&mut messages);
            element.as_widget_mut().update(
                tree,
                &event,
                Layout::new(node),
                mouse::Cursor::Available(point),
                &renderer,
                &mut iced::advanced::clipboard::Null,
                &mut shell,
                &Rectangle::with_size(SIZE),
            );
            let captured = shell.is_event_captured();
            (messages, captured)
        });
        for message in messages {
            let task = crate::update::update(app, message);
            self.run(app, task);
        }
        if matches!(event, Event::Keyboard(_)) {
            let status = if captured {
                iced::event::Status::Captured
            } else {
                iced::event::Status::Ignored
            };
            if let Some(message) = crate::window_event(event, status) {
                let task = crate::update::update(app, message);
                self.run(app, task);
            }
        }
    }

    /// Run a task the update returned, as the window would: its widget operations on this tree.
    fn run(&mut self, app: &mut App, task: iced::Task<Root>) {
        use iced::advanced::widget::operation::Outcome;
        use iced::futures::{FutureExt, StreamExt};
        let renderer = crate::grid::test_renderer();
        let mut pending = vec![task];
        while let Some(task) = pending.pop() {
            let Some(mut stream) = iced_runtime::task::into_stream(task) else {
                continue;
            };
            // One task chained to another may yield once between them, so an empty poll is not the
            // end; several in a row would be a wait on something outside the window.
            let mut empty = 0;
            loop {
                let action = match stream.next().now_or_never() {
                    Some(Some(action)) => action,
                    Some(None) => break,
                    None => {
                        empty += 1;
                        assert!(empty < 8, "widget tasks complete without external I/O");
                        continue;
                    }
                };
                empty = 0;
                match action {
                    iced_runtime::Action::Widget(mut operation) => loop {
                        self.with(app, |element, tree, node| {
                            element.as_widget_mut().operate(
                                tree,
                                Layout::new(node),
                                &renderer,
                                operation.as_mut(),
                            );
                        });
                        match operation.finish() {
                            Outcome::Chain(next) => operation = next,
                            _ => break,
                        }
                    },
                    iced_runtime::Action::Output(message) => {
                        pending.push(crate::update::update(app, message));
                    }
                    _ => {}
                }
            }
        }
    }

    fn click_field(&mut self, app: &mut App, index: usize) {
        let bounds = self.survey(app)[index].bounds;
        let at = bounds.center();
        for event in [
            mouse::Event::ButtonPressed(mouse::Button::Left),
            mouse::Event::ButtonReleased(mouse::Button::Left),
        ] {
            self.event(app, Event::Mouse(event), at);
        }
    }

    fn type_text(&mut self, app: &mut App, text: &str) {
        for c in text.chars() {
            let c = c.to_string();
            self.event(
                app,
                key(Key::Character(c.as_str().into()), Some(&c), Modifiers::NONE),
                Point::ORIGIN,
            );
        }
    }

    fn tab(&mut self, app: &mut App, backwards: bool) {
        let modifiers = if backwards {
            Modifiers::SHIFT
        } else {
            Modifiers::NONE
        };
        self.event(
            app,
            key(Key::Named(Named::Tab), None, modifiers),
            Point::ORIGIN,
        );
    }
}

fn key(key: Key, text: Option<&str>, modifiers: Modifiers) -> Event {
    Event::Keyboard(keyboard::Event::KeyPressed {
        key: key.clone(),
        modified_key: key,
        physical_key: keyboard::key::Physical::Unidentified(
            keyboard::key::NativeCode::Unidentified,
        ),
        location: keyboard::Location::Standard,
        modifiers,
        text: text.map(Into::into),
        repeat: false,
    })
}

fn arguments(app: &App) -> Vec<String> {
    app.project().clip(TrackId(1), 0).unwrap().events[0]
        .arguments
        .iter()
        .map(crate::control::argument_text)
        .collect()
}

/// A box by what it edits: `arg 2`, `path 0`, `chance`, or the field's own key for anything
/// else.
fn name(seen: &Seen) -> String {
    let id = format!("{:?}", seen.id);
    let number = |after: &str| {
        let rest = &id[id.find(after).unwrap() + after.len()..];
        rest[..rest.find(|c: char| !c.is_ascii_digit()).unwrap()].to_owned()
    };
    if id.contains("EventArgument") {
        format!("arg {}", number("argument: "))
    } else if id.contains("HitPath") {
        format!("path {}", number("place: "))
    } else if id.contains("HitChance") {
        "chance".to_owned()
    } else {
        id
    }
}

fn focused(strip: &mut Strip, app: &App) -> Option<String> {
    strip.survey(app).iter().find(|s| s.focused).map(name)
}

/// Click into the box named `which` and type `text` into it.
fn enter(strip: &mut Strip, app: &mut App, which: &str, text: &str) {
    let seen = strip.survey(app);
    let at = seen
        .iter()
        .position(|s| name(s) == which)
        .unwrap_or_else(|| {
            panic!(
                "no {which} among {:?}",
                seen.iter().map(name).collect::<Vec<_>>()
            )
        });
    strip.click_field(app, at);
    assert_eq!(focused(strip, app).as_deref(), Some(which));
    strip.type_text(app, text);
}

/// Tab (or Shift+Tab) `presses` times from `from`, naming the box that holds focus after each.
fn tabs(app: &mut App, from: &str, backwards: bool, presses: usize) -> Vec<Option<String>> {
    let mut strip = Strip::default();
    enter(&mut strip, app, from, "");
    (0..presses)
        .map(|_| {
            strip.tab(app, backwards);
            focused(&mut strip, app)
        })
        .collect()
}

fn names(list: &[&str]) -> Vec<Option<String>> {
    list.iter().map(|n| Some((*n).to_owned())).collect()
}

#[test]
fn tab_commits_the_box_and_focuses_the_next_and_shift_tab_goes_back() {
    let mut app = arguments_app();
    let mut strip = Strip::default();
    enter(&mut strip, &mut app, "arg 0", "9");
    assert_eq!(arguments(&app)[0], "0", "typed, not yet committed");
    strip.tab(&mut app, false);
    assert_eq!(arguments(&app)[0], "9", "Tab commits the box it leaves");
    assert_eq!(focused(&mut strip, &app).as_deref(), Some("arg 1"));
    assert!(
        app.clip_view.editor.selected.is_some(),
        "the hit stays selected"
    );
    strip.tab(&mut app, true);
    assert_eq!(focused(&mut strip, &app).as_deref(), Some("arg 0"));
}

#[test]
fn tab_skips_a_bool_toggle_it_cannot_focus() {
    let mut app = arguments_app();
    assert_eq!(
        tabs(&mut app, "arg 2", false, 1),
        names(&["arg 4"]),
        "argument 3 is a Bool"
    );
    assert_eq!(tabs(&mut app, "arg 4", true, 1), names(&["arg 2"]));
}

#[test]
fn tab_from_the_last_box_wraps_to_the_first_and_shift_tab_from_the_first_to_the_last() {
    let mut app = arguments_app();
    assert_eq!(
        tabs(&mut app, "chance", false, 3),
        names(&["arg 0", "arg 1", "arg 2"])
    );
    assert_eq!(
        tabs(&mut app, "arg 0", true, 3),
        names(&["chance", "arg 6", "arg 5"])
    );
}

#[test]
fn a_full_turn_of_tabs_visits_every_box_once_in_the_order_they_are_drawn() {
    let mut app = arguments_app();
    // The hit's Chance comes last, after its arguments, as it is drawn.
    let all = [
        "arg 1", "arg 2", "arg 4", "arg 5", "arg 6", "chance", "arg 0",
    ];
    assert_eq!(tabs(&mut app, "arg 0", false, 7), names(&all));
}

#[test]
fn the_path_boxes_come_first_in_the_cycle() {
    let mut app = path_app();
    assert_eq!(
        tabs(&mut app, "path 0", false, 5),
        names(&["arg 0", "arg 1", "chance", "path 0", "arg 0"])
    );
    assert_eq!(
        tabs(&mut app, "arg 0", true, 4),
        names(&["path 0", "chance", "arg 1", "arg 0"])
    );
}

#[test]
fn tab_outside_the_strip_still_moves_through_the_windows_fields() {
    let mut app = arguments_app();
    let mut strip = Strip::default();
    let tempo = strip
        .survey(&app)
        .iter()
        .position(|s| format!("{:?}", s.id).contains("field:Tempo"))
        .unwrap();
    strip.click_field(&mut app, tempo);
    strip.tab(&mut app, false);
    let now = focused(&mut strip, &app).unwrap();
    assert!(now.contains("SignatureNumerator"), "{now}");
}

/// Which of Clip View and Device View show.
fn views(app: &App) -> (bool, bool) {
    use crate::detail_switch::{View, shows};
    (shows(app, View::Clip), shows(app, View::Devices))
}

#[test]
fn command_option_3_and_4_toggle_clip_view_and_device_view_through_the_window_keys() {
    let mut app = arguments_app();
    // Room for both views above the grid's minimum.
    let _ = crate::update::update(&mut app, Root::WindowResized(SIZE));
    let mut strip = Strip::default();
    assert_eq!(views(&app), (true, false));
    let chord = Modifiers::COMMAND | Modifiers::ALT;
    for (digit, after) in [
        ("4", (true, true)),
        ("3", (false, true)),
        ("3", (true, true)),
        ("4", (true, false)),
        ("3", (false, false)),
    ] {
        strip.event(
            &mut app,
            key(Key::Character(digit.into()), None, chord),
            Point::ORIGIN,
        );
        assert_eq!(views(&app), after, "after Command-Option-{digit}");
    }
}

#[test]
fn shift_tab_with_no_field_focused_switches_between_clip_view_and_device_view() {
    let mut app = arguments_app();
    let mut strip = Strip::default();
    assert_eq!(focused(&mut strip, &app), None);
    strip.tab(&mut app, true);
    assert_eq!(views(&app), (false, true));
    strip.tab(&mut app, true);
    assert_eq!(views(&app), (true, false));
}

#[test]
fn shift_tab_in_a_field_steps_back_and_leaves_the_views_alone() {
    let mut app = arguments_app();
    let mut strip = Strip::default();
    enter(&mut strip, &mut app, "arg 1", "");
    strip.tab(&mut app, true);
    assert_eq!(focused(&mut strip, &app).as_deref(), Some("arg 0"));
    assert_eq!(views(&app), (true, false));
}

fn chances(app: &App) -> Vec<u8> {
    app.project()
        .clip(TrackId(1), 0)
        .unwrap()
        .events
        .iter()
        .map(|event| event.chance.percent())
        .collect()
}

fn chance_error(app: &App, event: usize) -> Option<&String> {
    let key =
        crate::inspector::field_key(TrackId(1), 0, crate::drafts::ClipField::HitChance { event });
    app.drafts.errors.get(&key)
}

fn press_return(strip: &mut Strip, app: &mut App) {
    strip.event(
        app,
        key(Key::Named(Named::Enter), None, Modifiers::NONE),
        Point::ORIGIN,
    );
}

#[test]
fn a_hits_chance_is_typed_in_its_box_and_what_isnt_a_whole_percentage_stays_outlined() {
    let mut app = arguments_app();
    let before = chances(&app);
    assert_eq!(
        before[0], 100,
        "a hit fires every time until told otherwise"
    );
    let mut strip = Strip::default();
    enter(&mut strip, &mut app, "chance", "25");
    press_return(&mut strip, &mut app);
    assert_eq!(chances(&app)[0], 25);
    assert_eq!(chances(&app)[1..], before[1..], "only the selected hit");
    for refused in ["x", "12.5"] {
        let mut strip = Strip::default();
        enter(&mut strip, &mut app, "chance", refused);
        press_return(&mut strip, &mut app);
        assert_eq!(chances(&app)[0], 25, "{refused} is refused");
        assert_eq!(
            chance_error(&app, 0).map(String::as_str),
            Some("Enter a whole percentage from 0 to 100"),
            "{refused}"
        );
    }
    // Typed with its sign, and committed by Tab as every box of the strip is.
    let mut strip = Strip::default();
    enter(&mut strip, &mut app, "chance", "60 %");
    strip.tab(&mut app, false);
    assert_eq!(chances(&app)[0], 60);
    assert_eq!(chance_error(&app, 0), None);
    // One edit: undo takes it back to the 25 before.
    app.engine
        .execute(qtable_engine::engine::Command::Undo)
        .unwrap();
    assert_eq!(chances(&app)[0], 25);
    // Past either end: that end.
    for (past, end) in [("101", 100), ("-3", 0)] {
        let mut strip = Strip::default();
        enter(&mut strip, &mut app, "chance", past);
        press_return(&mut strip, &mut app);
        assert_eq!(chances(&app)[0], end, "{past}");
    }
}

#[test]
fn a_message_hit_has_a_chance_box_too() {
    let project = qtable_engine::file::load(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/messages.ron"),
    )
    .unwrap();
    let mut app = app_of(project);
    let clip = app.project().clip(TrackId(1), 0).unwrap().clone();
    let index = clip
        .events
        .iter()
        .position(|event| event.definition.event().is_none())
        .expect("a message hit");
    let key = ClipKey {
        track: TrackId(1),
        slot: 0,
        id: clip.id,
        epoch: app.clip_view.editor.epoch,
    };
    app.clip_view.editor.select_hit(&clip, key, Some(index));
    let mut strip = Strip::default();
    enter(&mut strip, &mut app, "chance", "5");
    press_return(&mut strip, &mut app);
    assert_eq!(chances(&app)[index], 5);
}
