//! Typing at a dial or slider in the whole window: every event goes to the widgets of a retained
//! tree, then through the window's own event filter, with ticks between, as iced delivers them.
use crate::app::App;
use crate::control_focus::{View, test_registry::rectangles_in};
use crate::drafts::{ControlId, DraftKey, ParticlesField, SurfaceField};
use crate::messages::Message;
use iced::advanced::{
    Layout, Shell, layout,
    widget::{Operation, Tree, operation::Outcome},
};
use iced::{Event, Point, Rectangle, Size, keyboard, mouse};
use keyboard::{Key, key::Named};
use qtable_engine::edit::ProjectEdit;
use qtable_engine::engine::{Command, Engine};
use qtable_engine::model::{Control, DeviceId, NewDevice, ParticleParameter};
use std::time::Duration;

const SIZE: Size = Size::new(1400.0, 900.0);

pub(crate) struct Window {
    pub(crate) app: App,
    size: Size,
    tree: Tree,
    renderer: iced::Renderer,
    clock: crate::gesture_clock::test::Clock,
    pub(crate) cursor: Point,
}

impl Window {
    pub(crate) fn new(app: App) -> Self {
        Self {
            app,
            size: SIZE,
            tree: Tree::empty(),
            renderer: crate::grid::test_renderer(),
            clock: crate::gesture_clock::test::Clock::new(),
            cursor: Point::ORIGIN,
        }
    }

    pub(crate) fn sized(mut self, size: Size) -> Self {
        self.size = size;
        self
    }

    pub(crate) fn event(&mut self, event: Event) {
        self.clock.advance(Duration::from_millis(20));
        let mut messages = vec![];
        let captured = {
            let mut widget = crate::view::view(&self.app);
            self.tree.diff(&widget);
            let limits = layout::Limits::new(Size::ZERO, self.size);
            let node = widget
                .as_widget_mut()
                .layout(&mut self.tree, &self.renderer, &limits);
            let mut shell = Shell::new(&mut messages);
            widget.as_widget_mut().update(
                &mut self.tree,
                &event,
                Layout::new(&node),
                mouse::Cursor::Available(self.cursor),
                &self.renderer,
                &mut iced::advanced::clipboard::Null,
                &mut shell,
                &Rectangle::with_size(self.size),
            );
            shell.is_event_captured()
        };
        let status = if captured {
            iced::event::Status::Captured
        } else {
            iced::event::Status::Ignored
        };
        messages.extend(crate::window_event(event, status));
        messages.push(Message::Tick);
        let tasks: Vec<_> = messages
            .into_iter()
            .map(|message| crate::update::update(&mut self.app, message))
            .collect();
        for task in tasks {
            self.task(task);
        }
    }

    pub(crate) fn operate(&mut self, operation: &mut dyn Operation) {
        let mut widget = crate::view::view(&self.app);
        self.tree.diff(&widget);
        let limits = layout::Limits::new(Size::ZERO, self.size);
        let node = widget
            .as_widget_mut()
            .layout(&mut self.tree, &self.renderer, &limits);
        widget.as_widget_mut().operate(
            &mut self.tree,
            Layout::new(&node),
            &self.renderer,
            operation,
        );
    }

    pub(crate) fn task(&mut self, task: iced::Task<Message>) {
        use iced::futures::{FutureExt, StreamExt};
        let mut pending = vec![task];
        while let Some(task) = pending.pop() {
            let Some(mut stream) = iced_runtime::task::into_stream(task) else {
                continue;
            };
            // A batch may yield before it is done, so an empty poll or two is not its end. One that
            // waits on something outside the window (the preset folder) is let go.
            let mut empty = 0;
            while empty < 8 {
                let action = match stream.next().now_or_never() {
                    Some(Some(action)) => action,
                    Some(None) => break,
                    None => {
                        empty += 1;
                        continue;
                    }
                };
                empty = 0;
                match action {
                    iced_runtime::Action::Widget(mut operation) => loop {
                        self.operate(operation.as_mut());
                        match operation.finish() {
                            Outcome::Chain(next) => operation = next,
                            _ => break,
                        }
                    },
                    iced_runtime::Action::Output(message) => {
                        pending.push(crate::update::update(&mut self.app, message));
                    }
                    other => panic!("unexpected action in a widget task: {other:?}"),
                }
            }
        }
    }

    pub(crate) fn bounds(&self, control: ControlId) -> Rectangle {
        let mut widget = crate::view::view(&self.app);
        let found = rectangles_in(&mut widget, self.size);
        let of = |(id, bounds): &(ControlId, Rectangle)| (*id == control).then_some(*bounds);
        found.iter().find_map(of).expect("the control is shown")
    }

    pub(crate) fn click(&mut self, at: Point) {
        self.click_with(at, mouse::Button::Left);
    }

    pub(crate) fn click_with(&mut self, at: Point, button: mouse::Button) {
        self.cursor = at;
        for event in [
            mouse::Event::CursorMoved { position: at },
            mouse::Event::ButtonPressed(button),
            mouse::Event::ButtonReleased(button),
        ] {
            self.event(Event::Mouse(event));
        }
    }

    /// A key down and up, as the window reports both.
    pub(crate) fn key(&mut self, key: Key) {
        self.chord(key, keyboard::Modifiers::NONE);
    }

    pub(crate) fn chord(&mut self, key: Key, modifiers: keyboard::Modifiers) {
        let text = match &key {
            Key::Character(text) => Some(text.clone()),
            Key::Named(Named::Space) => Some(" ".into()),
            _ => None,
        };
        let physical_key =
            keyboard::key::Physical::Unidentified(keyboard::key::NativeCode::Unidentified);
        self.event(Event::Keyboard(keyboard::Event::KeyPressed {
            key: key.clone(),
            modified_key: key.clone(),
            physical_key,
            location: keyboard::Location::Standard,
            modifiers,
            text,
            repeat: false,
        }));
        self.event(Event::Keyboard(keyboard::Event::KeyReleased {
            key: key.clone(),
            modified_key: key,
            physical_key,
            location: keyboard::Location::Standard,
            modifiers,
        }));
    }

    pub(crate) fn type_text(&mut self, text: &str) {
        for c in text.chars() {
            self.key(Key::Character(c.to_string().into()));
        }
    }

    pub(crate) fn undo(&mut self) {
        self.app.engine.execute(Command::Undo).unwrap();
    }
}

/// A window with a control to type at, and how to read the value the set holds for it.
pub(crate) struct Face {
    pub(crate) window: Window,
    control: ControlId,
    value: Box<dyn Fn(&App) -> f64>,
}

pub(crate) fn device(kind: NewDevice) -> (App, DeviceId) {
    let engine = Engine::new(crate::files::new_project()).unwrap();
    let mut app = App::new(engine, "120".into(), None);
    let track = app.project().tracks[0].id;
    let select = crate::grid::Action::SelectTrack(track, false);
    let _ = crate::update::update(&mut app, Message::Grid(select));
    let edit = ProjectEdit::AddDevice {
        track,
        kind,
        at: None,
    };
    crate::edit_actions::run_edit(&mut app, Command::Edit(edit));
    let id = app.project().track(track).unwrap().devices[0].id;
    (app, id)
}

fn view_of(app: &App, id: DeviceId) -> qtable_engine::model::SurfaceView<'_> {
    let device = app.project().device(id).unwrap().1;
    device.surface_view(&app.project().definitions).unwrap()
}

pub(crate) fn surface(kind: Control, expanded: bool) -> Face {
    use super::surface_face::Action;
    let (mut app, id) = device(NewDevice::Surface);
    let act = |app: &mut App, action| {
        let message = Message::Device(super::Action::Surface(action));
        let _ = crate::update::update(app, message);
    };
    act(&mut app, Action::Add(id, true));
    let entry = view_of(&app, id).parameters()[0].clone();
    let edits = [
        qtable_engine::edit::DefinitionEdit::SetFieldControl {
            entry: entry.key.clone(),
            field: entry.fields[0].key.clone(),
            control: kind,
        },
        qtable_engine::edit::DefinitionEdit::SetFieldRange {
            entry: entry.key.clone(),
            field: entry.fields[0].key.clone(),
            range: Some([0.0, 10.0]),
        },
    ];
    for edit in edits {
        let edit = ProjectEdit::edit_definition_of(app.project(), id, edit).unwrap();
        app.engine.execute(Command::Edit(edit)).unwrap();
    }
    if app.project().device(id).unwrap().1.expanded != expanded {
        act(&mut app, Action::Fold(id));
    }
    Face {
        window: Window::new(app),
        control: ControlId::field(
            View::Track,
            DraftKey::Surface(id, SurfaceField::Face(true, 0, 0)),
        ),
        value: Box::new(move |app| {
            let surface = view_of(app, id);
            let entry = &surface.parameters()[0];
            surface.number(&entry.key, &entry.fields[0])
        }),
    }
}

fn particles() -> Face {
    let (app, id) = device(NewDevice::Particles);
    let parameter = ParticleParameter::Size;
    Face {
        window: Window::new(app),
        control: ControlId::field(
            View::Track,
            DraftKey::Particles(id, ParticlesField::Parameter(parameter)),
        ),
        value: Box::new(move |app| {
            let device = app.project().device(id).unwrap().1;
            device.particles().unwrap().values.get(parameter)
        }),
    }
}

/// Built one at a time: a window holds the test's clock.
type NamedFace = (&'static str, fn() -> Face);
const FACES: [NamedFace; 5] = [
    ("dial", || surface(Control::Dial, true)),
    ("dial, folded", || surface(Control::Dial, false)),
    ("slider", || surface(Control::Slider, true)),
    ("slider, folded", || surface(Control::Slider, false)),
    ("particles", particles),
];

#[test]
fn one_click_then_each_number_and_return_sets_a_value_of_its_own() {
    let mut wrong = vec![];
    for (name, face) in FACES {
        let Face {
            mut window,
            control,
            value,
        } = face();
        let before = value(&window.app);
        let at = window.bounds(control).center();
        window.click(at);
        let mut set = vec![before];
        for text in ["2", "3", "4"] {
            window.type_text(text);
            window.key(Key::Named(Named::Enter));
            set.push(value(&window.app));
        }
        if set != [before, 2.0, 3.0, 4.0] {
            wrong.push((name, "typed", set));
            continue;
        }
        let undone: Vec<f64> = (0..3)
            .map(|_| {
                window.undo();
                value(&window.app)
            })
            .collect();
        if undone != [3.0, 2.0, before] {
            wrong.push((name, "undone", undone));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

impl Window {
    /// The window as drawn, four bytes a pixel.
    fn pixels(&mut self) -> Vec<u8> {
        use iced::advanced::{Renderer as _, renderer::Headless};
        let mut widget = crate::view::view(&self.app);
        self.tree.diff(&widget);
        let limits = layout::Limits::new(Size::ZERO, SIZE);
        let node = widget
            .as_widget_mut()
            .layout(&mut self.tree, &self.renderer, &limits);
        self.renderer.reset(Rectangle::with_size(SIZE));
        widget.as_widget().draw(
            &self.tree,
            &mut self.renderer,
            &iced::Theme::Dark,
            &iced::advanced::renderer::Style::default(),
            Layout::new(&node),
            mouse::Cursor::Unavailable,
            &Rectangle::with_size(SIZE),
        );
        let size = Size::new(SIZE.width as u32, SIZE.height as u32);
        self.renderer
            .screenshot(size, 1.0, self.app.theme.desktop)
            .to_vec()
    }
}

/// The smallest box holding every pixel that differs near `area`, None when none does. The
/// meters elsewhere in the window move with what the control sends.
fn changed(before: &[u8], after: &[u8], area: Rectangle) -> Option<Rectangle> {
    let near = area.expand(40.0);
    let width = SIZE.width as usize;
    let differ = before
        .as_chunks::<4>()
        .0
        .iter()
        .zip(after.as_chunks::<4>().0);
    let boxes = differ
        .enumerate()
        .filter(|(_, (a, b))| a != b)
        .map(|(i, _)| {
            let at = Point::new((i % width) as f32, (i / width) as f32);
            Rectangle::new(at, Size::new(1.0, 1.0))
        });
    boxes
        .filter(|pixel| inside(*pixel, near))
        .reduce(|all, one| all.union(&one))
}

fn inside(area: Rectangle, outer: Rectangle) -> bool {
    area.x >= outer.x
        && area.y >= outer.y
        && area.x + area.width <= outer.x + outer.width
        && area.y + area.height <= outer.y + outer.height
}

#[test]
fn typing_covers_only_the_number_and_the_control_moves_at_return() {
    let mut wrong = vec![];
    // Unfolded, an unselected control wears the editor's outline, which would count as a change.
    for (name, face) in FACES
        .into_iter()
        .filter(|(name, _)| name.ends_with("folded") || *name == "particles")
    {
        let Face {
            mut window,
            control,
            ..
        } = face();
        let area = window.bounds(control);
        window.click(area.center());
        // Somewhere in the middle, so that the dial and the slider have a value to show.
        window.type_text("5");
        window.key(Key::Named(Named::Enter));
        // The corner brackets of the selected control give way to the field's own outline.
        window.app.control_focus.clear();
        let shown = window.pixels();
        window.app.control_focus.claim(control);
        window.type_text("7");
        let typing = window.pixels();
        if let Some(folder) = std::env::var_os("QTABLE_TEST_FACE_CAPTURE_DIR") {
            let file = std::path::Path::new(&folder).join(format!("typing-{name}.rgba"));
            std::fs::write(file, &typing).unwrap();
        }
        let field = changed(&shown, &typing, area).expect("the field shows");
        let number = if name.starts_with("dial") {
            // Under the knob, which spans 16 points about a centre 34 down.
            Rectangle {
                y: area.y + 51.0,
                height: area.height - 51.0,
                ..area
            }
        } else {
            // Inside the slider's own edge.
            Rectangle {
                x: area.x + 1.0,
                y: area.y + 1.0,
                width: area.width - 2.0,
                height: area.height - 2.0,
            }
        };
        if !inside(field, number) {
            wrong.push((name, "typing", field));
        }
        window.key(Key::Named(Named::Enter));
        window.app.control_focus.clear();
        let after = window.pixels();
        match changed(&shown, &after, area) {
            Some(moved) if inside(moved, area) => {}
            moved => wrong.push((name, "return", moved.unwrap_or_default())),
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// What follows a number can be typed or nudged at once, however the last one ended.
#[test]
fn the_control_stays_ready_after_escape_a_number_out_of_range_and_an_arrow() {
    let mut wrong = vec![];
    for (name, face) in FACES {
        let Face {
            mut window,
            control,
            value,
        } = face();
        let at = window.bounds(control).center();
        window.click(at);
        window.type_text("2");
        window.key(Key::Named(Named::Escape));
        window.type_text("3");
        window.key(Key::Named(Named::Enter));
        if value(&window.app) != 3.0 {
            wrong.push((name, "escape", value(&window.app)));
        }
        window.type_text("99999");
        window.key(Key::Named(Named::Enter));
        let most = value(&window.app);
        if most <= 3.0 || most >= 99999.0 {
            wrong.push((name, "past the end", most));
        }
        window.type_text("4");
        window.key(Key::Named(Named::Enter));
        if value(&window.app) != 4.0 {
            wrong.push((name, "after the end", value(&window.app)));
        }
        window.key(Key::Named(Named::ArrowUp));
        let up = value(&window.app);
        window.key(Key::Named(Named::ArrowDown));
        let down = value(&window.app);
        if up <= 4.0 || (down - 4.0).abs() > 1e-6 {
            wrong.push((name, "arrows", up));
        }
        window.type_text("5");
        window.key(Key::Named(Named::Enter));
        if value(&window.app) != 5.0 {
            wrong.push((name, "after an arrow", value(&window.app)));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// The dial shows while it is typed at, so it can be clicked: that lands the number, as any click
/// away does, and leaves the control ready for the next.
#[test]
fn a_click_on_the_control_itself_lands_what_is_typed_at_it() {
    let mut wrong = vec![];
    for (name, face) in FACES {
        let Face {
            mut window,
            control,
            value,
        } = face();
        let area = window.bounds(control);
        window.click(area.center());
        window.type_text("4");
        // On the knob, or the left of a slider: clear of the field.
        let y = area.y + (area.height / 2.0).min(34.0);
        window.click(Point::new(area.x + 15.0, y));
        let landed = value(&window.app);
        window.type_text("3");
        window.key(Key::Named(Named::Enter));
        if (landed, value(&window.app)) != (4.0, 3.0) {
            wrong.push((name, landed, value(&window.app)));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Empty ground: the grid between its tracks and its outputs, Main's column under its scenes, and
/// the chain right of its device. The grid takes a press on the first two for itself.
const EMPTY: [(f32, f32); 3] = [(700.0, 300.0), (1340.0, 330.0), (1200.0, 800.0)];

/// So does a press on empty ground, whatever takes it, once and as one undo step. The control keeps
/// its keys, unless the press selected something else.
#[test]
fn a_press_on_empty_ground_lands_what_is_typed() {
    let mut wrong = vec![];
    for (name, face) in FACES {
        for (empty, button) in EMPTY
            .into_iter()
            .flat_map(|at| [(at, mouse::Button::Left), (at, mouse::Button::Right)])
        {
            let Face {
                mut window,
                control,
                value,
            } = face();
            let before = value(&window.app);
            let at = window.bounds(control).center();
            window.click(at);
            window.type_text("4");
            window.click_with(Point::from(empty), button);
            let landed = value(&window.app);
            let kept = window.app.control_focus.has(control);
            window.type_text("3");
            window.key(Key::Named(Named::Enter));
            let next = value(&window.app);
            if kept {
                window.undo();
            }
            window.undo();
            let undone = value(&window.app);
            if (landed, next, undone) != (4.0, if kept { 3.0 } else { 4.0 }, before) {
                wrong.push((name, empty, button, kept, landed, next, undone));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// A click on the chain's empty ground selects nothing, so the control stays ready.
#[test]
fn a_click_beside_the_device_leaves_the_control_its_keys() {
    let mut wrong = vec![];
    for (name, face) in FACES {
        let Face {
            mut window,
            control,
            value,
        } = face();
        let at = window.bounds(control).center();
        window.click(at);
        window.type_text("4");
        window.click(Point::from(EMPTY[2]));
        let selected = window.app.control_focus.has(control);
        window.type_text("3");
        window.key(Key::Named(Named::Enter));
        if (selected, value(&window.app)) != (true, 3.0) {
            wrong.push((name, selected, value(&window.app)));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
