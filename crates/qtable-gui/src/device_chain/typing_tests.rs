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

pub(crate) const SIZE: Size = Size::new(1400.0, 900.0);

pub(crate) struct Window {
    pub(crate) app: App,
    size: Size,
    tree: Tree,
    pub(crate) renderer: iced::Renderer,
    clock: crate::gesture_clock::test::Clock,
    pub(crate) cursor: Point,
    /// Draw with the pointer where it is, not outside the window.
    pub(crate) pointer_drawn: bool,
    /// The ink of text given none, in place of the one the running app hands down.
    pub(crate) default_ink: Option<iced::Color>,
    /// How long the last picture took before the renderer had it.
    pub(crate) built: Duration,
    /// When it was made, and drawn as at: a caret blinks by the machine's clock, and one drawn before the
    /// last key always shows, so two pictures of a window are the same.
    made: iced::time::Instant,
}

/// Where a drop may land is noted as it is drawn, however small.
pub(crate) const ANY_SCALE: f32 = 0.05;

impl Window {
    pub(crate) fn new(app: App) -> Self {
        Self {
            app,
            size: SIZE,
            tree: Tree::empty(),
            renderer: crate::grid::test_renderer(),
            clock: crate::gesture_clock::test::Clock::new(),
            cursor: Point::ORIGIN,
            pointer_drawn: false,
            default_ink: None,
            built: Duration::ZERO,
            made: iced::time::Instant::now(),
        }
    }

    pub(crate) fn sized(mut self, size: Size) -> Self {
        self.size = size;
        self
    }

    /// Lays the window out at another size, as iced does for a new zoom: the app hears nothing of it.
    pub(crate) fn resize(&mut self, size: Size) {
        self.size = size;
    }

    pub(crate) fn size(&self) -> Size {
        self.size
    }

    /// The frames for the control under the pointer with Command held.
    pub(crate) fn pointed(&self) -> Vec<(Rectangle, bool)> {
        crate::control::map_layer::pointed(&self.tree)
    }

    /// Long enough that the next click begins afresh, and is no second click of a double one.
    pub(crate) fn rest(&mut self) {
        self.clock.advance(Duration::from_secs(1));
    }

    pub(crate) fn event(&mut self, event: Event) {
        self.events(vec![event]);
    }

    /// `events` in one frame, as iced takes what came since the last: what lies over the window hears all of
    /// them first, then the window each that was left, and then the app.
    pub(crate) fn events(&mut self, events: Vec<Event>) {
        use iced::event::Status;
        self.clock.advance(Duration::from_millis(20));
        let mut messages = vec![];
        let mut statuses = vec![Status::Ignored; events.len()];
        {
            let mut widget = crate::view::view(&self.app);
            self.tree.diff(&widget);
            let limits = layout::Limits::new(Size::ZERO, self.size);
            let node = widget
                .as_widget_mut()
                .layout(&mut self.tree, &self.renderer, &limits);
            let screen = Rectangle::with_size(self.size);
            let mut cursor = mouse::Cursor::Available(self.cursor);
            if let Some(mut overlay) = widget.as_widget_mut().overlay(
                &mut self.tree,
                Layout::new(&node),
                &self.renderer,
                &screen,
                iced::Vector::ZERO,
            ) {
                let overlay = overlay.as_overlay_mut();
                let node = overlay.layout(&self.renderer, self.size);
                for (event, status) in events.iter().zip(&mut statuses) {
                    let mut shell = Shell::new(&mut messages);
                    overlay.update(
                        event,
                        Layout::new(&node),
                        cursor,
                        &self.renderer,
                        &mut iced::advanced::clipboard::Null,
                        &mut shell,
                    );
                    *status = shell.event_status();
                }
                let pointer = overlay.mouse_interaction(Layout::new(&node), cursor, &self.renderer);
                if pointer != mouse::Interaction::None {
                    cursor = mouse::Cursor::Unavailable;
                }
            }
            for (event, status) in events.iter().zip(&mut statuses) {
                if *status == Status::Captured {
                    continue;
                }
                let mut shell = Shell::new(&mut messages);
                widget.as_widget_mut().update(
                    &mut self.tree,
                    event,
                    Layout::new(&node),
                    cursor,
                    &self.renderer,
                    &mut iced::advanced::clipboard::Null,
                    &mut shell,
                    &screen,
                );
                *status = shell.event_status();
            }
        }
        if self.app.device_drag.is_some() {
            // The running app has drawn since it last built its view, which is what notes where a
            // drop may land.
            self.picture(ANY_SCALE);
        }
        let heard = events.into_iter().zip(statuses);
        messages.extend(heard.filter_map(|(event, status)| crate::window_event(event, status)));
        messages.push(Message::Tick);
        let tasks: Vec<_> = messages
            .into_iter()
            .map(|message| crate::update::update(&mut self.app, message))
            .collect();
        for task in tasks {
            self.task(task);
        }
    }

    /// Whether anything shows over the window: a dropdown's list, or a tooltip.
    pub(crate) fn covered(&mut self) -> bool {
        self.cover().is_some()
    }

    /// Where that lies.
    pub(crate) fn cover(&mut self) -> Option<Rectangle> {
        let mut widget = crate::view::view(&self.app);
        self.tree.diff(&widget);
        let limits = layout::Limits::new(Size::ZERO, self.size);
        let node = widget
            .as_widget_mut()
            .layout(&mut self.tree, &self.renderer, &limits);
        let overlay = widget.as_widget_mut().overlay(
            &mut self.tree,
            Layout::new(&node),
            &self.renderer,
            &Rectangle::with_size(self.size),
            iced::Vector::ZERO,
        );
        let node = overlay?.as_overlay_mut().layout(&self.renderer, self.size);
        // A group of lists fills the window; the list is inside it.
        fn list(layout: Layout<'_>) -> Rectangle {
            layout.children().next().map_or(layout.bounds(), list)
        }
        Some(list(Layout::new(&node)))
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
                    // The window has no iced window behind it, so what is asked of one goes nowhere.
                    iced_runtime::Action::Window(iced_runtime::window::Action::GetLatest(to)) => {
                        let _ = to.send(None);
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
        for event in Self::press(key, modifiers) {
            self.event(event);
        }
    }

    /// A key that goes down and stays there.
    pub(crate) fn hold(&mut self, key: Key) {
        let [down, _] = Self::press(key, keyboard::Modifiers::NONE);
        self.event(down);
    }

    /// What the system sends of a key that stays down.
    pub(crate) fn repeat(&mut self, key: Key) {
        let [mut down, _] = Self::press(key, keyboard::Modifiers::NONE);
        if let Event::Keyboard(keyboard::Event::KeyPressed { repeat, .. }) = &mut down {
            *repeat = true;
        }
        self.event(down);
    }

    /// A key that was held comes up.
    pub(crate) fn release(&mut self, key: Key) {
        let [_, up] = Self::press(key, keyboard::Modifiers::NONE);
        self.event(up);
    }

    /// Every key of `keys` down and up in one frame.
    pub(crate) fn at_once(&mut self, keys: impl IntoIterator<Item = (Key, keyboard::Modifiers)>) {
        let keys = keys.into_iter();
        self.events(
            keys.flat_map(|(key, held)| Self::press(key, held))
                .collect(),
        );
    }

    fn press(key: Key, modifiers: keyboard::Modifiers) -> [Event; 2] {
        let text = match &key {
            Key::Character(text) => Some(text.clone()),
            Key::Named(Named::Space) => Some(" ".into()),
            // As macOS sends it.
            Key::Named(Named::Escape) => Some("\u{1b}".into()),
            _ => None,
        };
        let physical_key =
            keyboard::key::Physical::Unidentified(keyboard::key::NativeCode::Unidentified);
        let down = keyboard::Event::KeyPressed {
            key: key.clone(),
            modified_key: key.clone(),
            physical_key,
            location: keyboard::Location::Standard,
            modifiers,
            text,
            repeat: false,
        };
        let up = keyboard::Event::KeyReleased {
            key: key.clone(),
            modified_key: key,
            physical_key,
            location: keyboard::Location::Standard,
            modifiers,
        };
        [Event::Keyboard(down), Event::Keyboard(up)]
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

/// The least sizes `task` asks the window to take.
pub(crate) fn window_actions(task: iced::Task<Message>) -> Vec<Option<Size>> {
    use iced::futures::{FutureExt, StreamExt};
    use iced_runtime::{Action, window};
    let mut stream = iced_runtime::task::into_stream(task).expect("something is asked");
    let mut asked = vec![];
    while let Some(Some(action)) = stream.next().now_or_never() {
        match action {
            Action::Window(window::Action::GetLatest(to)) => {
                to.send(Some(iced::window::Id::unique())).unwrap();
            }
            Action::Window(window::Action::SetMinSize(_, size)) => asked.push(size),
            other => panic!("unexpected action: {other:?}"),
        }
    }
    asked
}

/// A window with a control to type at, and how to read the value the set holds for it.
pub(crate) struct Face {
    pub(crate) window: Window,
    pub(crate) control: ControlId,
    value: Box<dyn Fn(&App) -> f64>,
}

impl Face {
    pub(crate) fn control(&self) -> ControlId {
        self.control
    }

    pub(crate) fn value(&self) -> f64 {
        (self.value)(&self.window.app)
    }
}

pub(crate) fn device(kind: NewDevice) -> (App, DeviceId) {
    let mut set = crate::files::new_project();
    // A new set's Main sends to a port that someone at this machine may be listening on.
    set.main.destination_mut().unwrap().port = 9;
    let engine = Engine::new(set).unwrap();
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
        crate::device_chain::press_fold(&mut app, id);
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

fn particles(parameter: ParticleParameter) -> Face {
    let (mut app, id) = device(NewDevice::Particles);
    // Closed, so there is chain to its right.
    let expanded = false;
    let close = ProjectEdit::SetDeviceExpanded {
        device: id,
        expanded,
    };
    crate::edit_actions::run_edit(&mut app, Command::Edit(close));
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
const FACES: [NamedFace; 7] = [
    ("dial", || surface(Control::Dial, true)),
    ("dial, folded", || surface(Control::Dial, false)),
    ("slider", || surface(Control::Slider, true)),
    ("slider, folded", || surface(Control::Slider, false)),
    ("particles, dial beside", || {
        particles(ParticleParameter::Size)
    }),
    ("particles, dial over", || {
        particles(ParticleParameter::DriftSpeed)
    }),
    ("particles, slider", || particles(ParticleParameter::Spread)),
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
    /// Where a right-click opens the menu of the device `id`: its title bar.
    pub(crate) fn title(&mut self, id: DeviceId) -> Point {
        let target = Some(crate::context_menu::MenuTarget::Device(id));
        let foot = self.size.height;
        for y in (0..40).map(|step| foot - 260.0 + 6.0 * step as f32) {
            for x in [60.0, 400.0, 800.0] {
                self.click_with(Point::new(x, y), mouse::Button::Right);
                let found = self.app.menu_target() == target;
                self.app.close_overlay();
                if found {
                    return Point::new(x, y);
                }
            }
        }
        panic!("no title bar of {id:?}");
    }

    /// Opens the menu at `at` and chooses `label` by the keyboard.
    pub(crate) fn choose_in_menu(&mut self, at: Point, label: &str) {
        self.click_with(at, mouse::Button::Right);
        self.reach_in_menu(label);
        self.key(Key::Named(Named::Enter));
        assert!(self.app.overlay.is_none(), "the menu closes");
    }

    /// Goes down the open menu to `label` by the keyboard.
    pub(crate) fn reach_in_menu(&mut self, label: &str) {
        use crate::context_menu::{Entry, current_entries};
        let menu = self.app.menu_target().expect("a menu is open");
        let row = (current_entries(&self.app, menu).into_iter())
            .filter_map(|entry| match entry {
                Entry::Command {
                    label,
                    enabled: true,
                    ..
                } => Some(label.to_owned()),
                Entry::Choice { label, .. } => Some(label),
                _ => None,
            })
            .position(|row| row == label)
            .expect("the menu offers it");
        for _ in 0..=row {
            self.key(Key::Named(Named::ArrowDown));
        }
    }

    /// The window as drawn, four bytes a pixel.
    pub(crate) fn pixels(&mut self) -> Vec<u8> {
        self.draw(1.0, false)
    }

    /// A picture of the window, two pixels to the point, with the pointer outside it.
    pub(crate) fn picture(&mut self, scale: f32) -> Vec<u8> {
        self.draw(scale, true)
    }

    /// How far the top edge of `bounds` stands out from the ground just over it, `x` along it.
    pub(crate) fn edge_contrast(&mut self, bounds: iced::Rectangle, x: f32) -> f32 {
        let (width, pixels) = (self.size.width as usize, self.picture(1.0));
        let (column, top) = (bounds.x + x * bounds.width, bounds.y.round() as usize);
        let at = |row: usize| {
            let from = (row * width + column as usize) * 4;
            iced::Color::from_rgb8(pixels[from], pixels[from + 1], pixels[from + 2])
        };
        crate::control::theme::contrast(at(top), at(top - 2))
    }

    /// The window at `scale` pixels to the point. A button draws disabled until its first redraw, which
    /// lasts no longer than its widget: with `redraw` every button has had one.
    fn draw(&mut self, scale: f32, redraw: bool) -> Vec<u8> {
        use iced::advanced::{Renderer as _, renderer::Headless};
        let started = std::time::Instant::now();
        let mut widget = crate::view::view(&self.app);
        self.tree.diff(&widget);
        let limits = layout::Limits::new(Size::ZERO, self.size);
        let node = widget
            .as_widget_mut()
            .layout(&mut self.tree, &self.renderer, &limits);
        let now = iced::window::Event::RedrawRequested(self.made);
        let event = redraw.then_some(Event::Window(now));
        let cursor = if self.pointer_drawn {
            mouse::Cursor::Available(self.cursor)
        } else {
            mouse::Cursor::Unavailable
        };
        let mut messages = vec![];
        if let Some(event) = &event {
            widget.as_widget_mut().update(
                &mut self.tree,
                event,
                Layout::new(&node),
                cursor,
                &self.renderer,
                &mut iced::advanced::clipboard::Null,
                &mut Shell::new(&mut messages),
                &Rectangle::with_size(self.size),
            );
        }
        self.renderer.reset(Rectangle::with_size(self.size));
        // What the running app hands down: text with no colour of its own takes the theme's.
        let theme = crate::style::live_theme(&self.app.theme);
        let base = crate::style::window(&self.app.theme, &theme);
        let style = iced::advanced::renderer::Style {
            text_color: self.default_ink.unwrap_or(base.text_color),
        };
        widget.as_widget().draw(
            &self.tree,
            &mut self.renderer,
            &theme,
            &style,
            Layout::new(&node),
            cursor,
            &Rectangle::with_size(self.size),
        );
        let overlay = widget.as_widget_mut().overlay(
            &mut self.tree,
            Layout::new(&node),
            &self.renderer,
            &Rectangle::with_size(self.size),
            iced::Vector::ZERO,
        );
        if let Some(mut overlay) = overlay {
            let node = overlay.as_overlay_mut().layout(&self.renderer, self.size);
            if let Some(event) = &event {
                overlay.as_overlay_mut().update(
                    event,
                    Layout::new(&node),
                    cursor,
                    &self.renderer,
                    &mut iced::advanced::clipboard::Null,
                    &mut Shell::new(&mut messages),
                );
            }
            self.renderer
                .with_layer(Rectangle::with_size(self.size), |renderer| {
                    overlay.as_overlay_mut().draw(
                        renderer,
                        &theme,
                        &style,
                        Layout::new(&node),
                        cursor,
                    );
                });
        }
        self.built = started.elapsed();
        let size = Size::new(
            (self.size.width * scale) as u32,
            (self.size.height * scale) as u32,
        );
        self.renderer
            .screenshot(size, scale, base.background_color)
            .to_vec()
    }
}

/// The smallest box holding every pixel that differs near `area`, None when none does. The
/// meters elsewhere in the window move with what the control sends, and so does the message at
/// the foot of a closed Surface, which starts 8 below a control that fills its module.
fn changed(before: &[u8], after: &[u8], area: Rectangle) -> Option<Rectangle> {
    let near = area.expand(6.0);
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
        .filter(|(name, _)| name.ends_with("folded") || name.starts_with("particles"))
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
        use crate::control::dial::{Form, parts};
        let number = if name.starts_with("dial") {
            parts(area, Form::Fit).1
        } else if name.ends_with("dial over") {
            parts(area, Form::Under).1
        } else if name.ends_with("dial beside") {
            // The number's own place is too narrow to type in: it takes a little of the knob.
            let number = parts(area, Form::Beside).1;
            Rectangle {
                x: number.x - 12.0,
                width: number.width + 12.0,
                ..number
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
        // The outline of the field the keys go to stands one point outside it.
        if !inside(field, number.expand(1.0)) {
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

/// A folded Surface's event with one text argument, and the text it holds.
fn text_argument() -> (Window, ControlId, fn(&App) -> String) {
    use super::surface_face::Action;
    use qtable_engine::edit::DefinitionEdit;
    use qtable_engine::model::FieldType;
    let (mut app, id) = device(NewDevice::Surface);
    let add = Message::Device(super::Action::Surface(Action::Add(id, false)));
    let _ = crate::update::update(&mut app, add);
    let entry = view_of(&app, id).events()[0].key.clone();
    let add = DefinitionEdit::AddField {
        entry: entry.clone(),
        value_type: FieldType::String,
    };
    let edit = ProjectEdit::edit_definition_of(app.project(), id, add).unwrap();
    app.engine.execute(Command::Edit(edit)).unwrap();
    let field = view_of(&app, id).events()[0].fields.len() - 1;
    let control = ControlId::field(
        View::Track,
        DraftKey::Surface(id, SurfaceField::Face(false, 0, field)),
    );
    let text = |app: &App| {
        let device = &app.project().tracks[0].devices[0];
        let surface = device.surface_view(&app.project().definitions).unwrap();
        let event = &surface.events()[0];
        surface.text(&event.key, event.fields.last().unwrap())
    };
    (Window::new(app), control, text)
}

/// Text on a face lands at a press on empty ground too, once and as one undo step.
#[test]
fn a_press_on_empty_ground_lands_text_typed_on_a_face() {
    let mut wrong = vec![];
    for empty in EMPTY {
        let (mut window, control, text) = text_argument();
        let before = text(&window.app);
        let at = window.bounds(control).center();
        window.click(at);
        window.type_text("hi");
        // A press inside the field lands nothing.
        window.click(at);
        let open = window.app.device_chain.face.exact.is_some();
        window.click(Point::from(empty));
        let landed = text(&window.app);
        let closed = window.app.device_chain.face.exact.is_none();
        window.undo();
        if (open, closed, landed.contains("hi")) != (true, true, true)
            || text(&window.app) != before
        {
            wrong.push((empty, open, closed, landed));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Tab from a number typed over a slider or dial lands it, and goes on to the next field from
/// there, not to the window's first.
#[test]
fn tab_lands_what_is_typed_over_a_control_and_goes_on_from_it() {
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
        window.key(Key::Named(Named::Tab));
        let landed = value(&window.app);
        let reached = window.app.control_focus.current();
        // A face's controls are the window's last fields; two of Particles' have others after them.
        let next = match control.field_key() {
            Some(DraftKey::Particles(id, field)) => {
                use ParticleParameter as P;
                let ParticlesField::Parameter(typed) = field else {
                    unreachable!("a parameter's control")
                };
                // The next number box: a slider or dial takes no Tab.
                let after = match typed {
                    P::Spread => Some(P::CentreX),
                    P::Size => Some(P::SizeSpread),
                    _ => None,
                };
                after.map(|parameter| {
                    let field = ParticlesField::Parameter(parameter);
                    ControlId::field(View::Track, DraftKey::Particles(id, field))
                })
            }
            _ => None,
        };
        if (landed, reached) != (4.0, next) {
            wrong.push((name, landed, reached));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// With nothing to say, the status bar opened an empty tooltip under the pointer: a small dark
/// rectangle just above it (seen while dragging a Float box down there, reported 2026-11-16).
#[test]
fn the_status_bar_opens_no_empty_tooltip_under_a_dragged_number_or_a_bare_pointer() {
    /// What is drawn in the strip above the status bar, where its tooltips open.
    fn above_the_bar(window: &mut Window) -> Vec<u8> {
        let row = SIZE.width as usize * 4;
        window.pixels()[(SIZE.height as usize - 56) * row..(SIZE.height as usize - 26) * row]
            .to_vec()
    }
    fn point_at(window: &mut Window, position: Point) {
        window.cursor = position;
        window.event(Event::Mouse(mouse::Event::CursorMoved { position }));
    }
    let on_the_bar = Point::new(200.0, SIZE.height - 12.0);
    for dragging in [true, false] {
        let Face {
            mut window,
            control,
            ..
        } = surface(Control::NumberBox, true);
        window.app.status.clear();
        let from = window.bounds(control).center();
        point_at(&mut window, from);
        if dragging {
            window.event(Event::Mouse(mouse::Event::ButtonPressed(
                mouse::Button::Left,
            )));
        }
        let before = above_the_bar(&mut window);
        point_at(&mut window, on_the_bar);
        assert_eq!(window.app.status.message(), None);
        if dragging && let Some(folder) = std::env::var_os("QTABLE_TEST_FACE_CAPTURE_DIR") {
            let file = std::path::Path::new(&folder).join("status-bar-drag.rgba");
            std::fs::write(file, window.pixels()).unwrap();
        }
        assert!(
            above_the_bar(&mut window) == before,
            "something is drawn above the bar, dragging: {dragging}"
        );
        // A message still opens one, to be read whole.
        window.app.status.show_error("a path too long for the bar");
        point_at(&mut window, on_the_bar);
        assert!(above_the_bar(&mut window) != before);
    }
}
