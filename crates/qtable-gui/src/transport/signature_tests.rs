use super::*;
use crate::drafts::DraftKey::{self, SignatureDenominator, SignatureNumerator};
use iced::advanced::{Layout, Shell, layout, widget::Tree};
use iced::keyboard::{self, Key, Modifiers, key::Named};
use iced::{Event, Point, Rectangle, Size, mouse};
use qtable_engine::{
    engine::{Command, Engine},
    model::{Scene, SceneId, TimeSignature},
};

fn app() -> App {
    App::new(
        Engine::new(crate::files::new_project()).unwrap(),
        "120".into(),
        None,
    )
}
fn key(key: Key, text: Option<&str>) -> Event {
    Event::Keyboard(keyboard::Event::KeyPressed {
        key: key.clone(),
        modified_key: key,
        physical_key: keyboard::key::Physical::Unidentified(
            keyboard::key::NativeCode::Unidentified,
        ),
        location: keyboard::Location::Standard,
        modifiers: Modifiers::NONE,
        text: text.map(Into::into),
        repeat: false,
    })
}
struct Field {
    key: DraftKey,
    tree: Option<Tree>,
}
impl Field {
    fn new(key: DraftKey) -> Self {
        Self { key, tree: None }
    }
    fn event(&mut self, app: &mut App, event: Event, point: Point) {
        let renderer = crate::grid::test_renderer();
        let messages = {
            let mut element = signature_field(app, self.key);
            let tree = self.tree.get_or_insert_with(|| Tree::new(&element));
            tree.diff(&element);
            let size = Size::new(150.0, 40.0);
            let node = element.as_widget_mut().layout(
                tree,
                &renderer,
                &layout::Limits::new(Size::ZERO, size),
            );
            let mut messages = Vec::new();
            element.as_widget_mut().update(
                tree,
                &event,
                Layout::new(&node),
                mouse::Cursor::Available(point),
                &renderer,
                &mut iced::advanced::clipboard::Null,
                &mut Shell::new(&mut messages),
                &Rectangle::with_size(size),
            );
            messages
        };
        for message in messages {
            let _ = crate::update::update(app, message);
        }
    }
    fn click(&mut self, app: &mut App) {
        self.event(
            app,
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
            Point::new(8.0, 8.0),
        );
        self.event(
            app,
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
            Point::new(8.0, 8.0),
        );
    }
    fn type_text(&mut self, app: &mut App, text: &str) {
        self.click(app);
        for c in text.chars() {
            self.event(
                app,
                key(Key::Character(c.to_string().into()), Some(&c.to_string())),
                Point::ORIGIN,
            );
        }
    }
    fn named(&mut self, app: &mut App, named: Named) {
        self.event(app, key(Key::Named(named), None), Point::ORIGIN);
    }
}
fn sync(app: &mut App) {
    let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while app.engine.snapshot().time_signature != app.project().time_signature {
        assert!(std::time::Instant::now() < until);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    app.snapshot = app.engine.snapshot();
}

#[test]
fn real_signature_fields_coerce_typed_values_step_denominators_and_preserve_invalid_drafts() {
    let mut app = app();
    let mut n = Field::new(SignatureNumerator);
    n.type_text(&mut app, "100");
    n.named(&mut app, Named::Enter);
    assert_eq!(app.project().time_signature.numerator(), 99);
    assert!(!app.drafts.values.contains_key(&SignatureNumerator));
    sync(&mut app);
    let mut d = Field::new(SignatureDenominator);
    d.type_text(&mut app, "3");
    d.named(&mut app, Named::Enter);
    assert_eq!(app.project().time_signature.denominator(), 4);
    for expected in [8, 16, 16] {
        d.named(&mut app, Named::ArrowUp);
        assert_eq!(app.project().time_signature.denominator(), expected);
        sync(&mut app);
    }
    for expected in [8, 4, 2, 1, 1] {
        d.named(&mut app, Named::ArrowDown);
        assert_eq!(app.project().time_signature.denominator(), expected);
        sync(&mut app);
    }
    n.type_text(&mut app, "no");
    n.named(&mut app, Named::Enter);
    assert_eq!(
        app.drafts
            .values
            .get(&SignatureNumerator)
            .map(String::as_str),
        Some("no")
    );
    assert!(app.drafts.errors.contains_key(&SignatureNumerator));
    assert!(app.status.message().unwrap().contains("number"));
    assert_eq!(app.pending_field, Some(SignatureNumerator));
}

#[test]
fn real_signature_drag_applies_during_motion_as_one_undo_step() {
    let mut app = app();
    let mut field = Field::new(SignatureNumerator);
    let _ = crate::update::update(&mut app, Message::PointerPressed);
    field.event(
        &mut app,
        Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
        Point::new(8.0, 8.0),
    );
    for y in [-8.0, -24.0] {
        field.event(
            &mut app,
            Event::Mouse(mouse::Event::CursorMoved {
                position: Point::new(8.0, y),
            }),
            Point::new(8.0, y),
        );
    }
    assert!(
        app.project().time_signature.numerator() > 4,
        "applied before release"
    );
    field.event(
        &mut app,
        Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
        Point::new(8.0, -24.0),
    );
    let _ = crate::update::update(&mut app, Message::CheckFieldFocus);
    app.engine.execute(Command::Undo).unwrap();
    assert_eq!(app.project().time_signature, TimeSignature::default());
    assert!(!app.engine.can_undo());
}

#[test]
fn signature_fields_have_fixed_equal_widths_and_show_a_scenes_signature() {
    let mut app = app();
    let mut scene = Scene::new(SceneId(9), "Meter");
    scene.time_signature = Some(TimeSignature::new(12, 16).unwrap());
    // Use a loaded set, then launch the scene through the ordinary command path.
    let mut project = app.project().clone();
    scene.id = project.scenes[0].id;
    project.scenes[0] = scene;
    app.engine.execute(Command::LoadProject(project)).unwrap();
    app.engine
        .execute(Command::LaunchScene {
            scene: app.project().scenes[0].id,
        })
        .unwrap();
    let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while app.engine.snapshot().time_signature.numerator() != 12 {
        assert!(std::time::Instant::now() < until);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    app.engine.follow_transport();
    app.snapshot = app.engine.snapshot();
    let mut field = Field::new(SignatureDenominator);
    field.click(&mut app);
    field.named(&mut app, Named::ArrowDown);
    assert_eq!(
        app.project().time_signature,
        TimeSignature::new(12, 8).unwrap()
    );
    let widths = |app: &App| {
        let mut bar = view(app);
        crate::control_focus::test_registry::rectangles_in(&mut bar, Size::new(1800.0, 40.0))
            .into_iter()
            .filter(|(id, _)| {
                [SignatureNumerator, SignatureDenominator]
                    .into_iter()
                    .any(|key| *id == ControlId::field(View::ControlBar, key))
            })
            .map(|(_, rect)| rect.width)
            .collect::<Vec<_>>()
    };
    let before = widths(&app);
    assert_eq!(before.len(), 2);
    assert_eq!(before[0], before[1]);
    app.snapshot.time_signature = TimeSignature::default();
    assert_eq!(widths(&app), before);
}
