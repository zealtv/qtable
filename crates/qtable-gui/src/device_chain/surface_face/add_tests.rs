//! The + Param button: its word adds a slider at once, and its arrow lists the controls a parameter can start with
//! (decided 2026-12-30).
use super::definitions::control_names;
use super::display_tests::voice;
use super::*;
use crate::control_focus::{ControlOwner, View};
use crate::device_chain::typing_tests::Window;
use crate::drafts::ControlId;
use iced::keyboard::{Key, Modifiers, key::Named};
use iced::{Point, Rectangle};

struct Adds {
    window: Window,
    id: DeviceId,
}

impl Adds {
    fn new() -> Self {
        let (app, id) = voice();
        let window = Window::new(app).sized(iced::Size::new(2000.0, 900.0));
        Self { window, id }
    }

    fn button(&self) -> ControlId {
        let owner = ControlOwner::Device(self.id);
        ControlId::action(View::Track, "target-add-parameter", owner)
    }

    fn bounds(&self) -> Rectangle {
        self.window.bounds(self.button())
    }

    fn press_word(&mut self) {
        let bounds = self.bounds();
        self.window
            .click(Point::new(bounds.x + 20.0, bounds.center_y()));
    }

    fn press_arrow(&mut self) {
        let bounds = self.bounds();
        let arrow = Point::new(bounds.x + bounds.width - 6.0, bounds.center_y());
        self.window.click(arrow);
        // Off the control, so that no tooltip shows over the window either.
        self.window.cursor = Point::ORIGIN;
    }

    fn key(&mut self, name: Named) {
        self.window.key(Key::Named(name));
    }

    /// Steps down to the row called `name`, from none lit, and chooses it.
    fn choose(&mut self, name: &str) {
        let float = FieldDef::new(
            qtable_engine::model::FieldKey("f1".into()),
            FieldType::Float,
            true,
        );
        let names = control_names(&[float], 0, true);
        let row = names.iter().position(|row| row == name).expect(name);
        for _ in 0..=row {
            self.key(Named::ArrowDown);
        }
        self.key(Named::Enter);
    }

    fn count(&self) -> usize {
        let (_, surface) = surface(&self.window.app, self.id).unwrap();
        surface.parameters().len()
    }

    /// The last parameter's own path, and what its arguments have.
    fn last(&self) -> (String, Vec<FieldDef>) {
        let (_, surface) = surface(&self.window.app, self.id).unwrap();
        let last = surface.parameters().last().unwrap();
        (last.path.text().to_owned(), last.fields.clone())
    }
}

#[test]
fn the_word_adds_a_slider_and_the_arrow_only_opens_the_list() {
    let mut adds = Adds::new();
    let before = adds.count();
    adds.press_word();
    assert_eq!(adds.count(), before + 1);
    assert!(!adds.window.covered());
    let (_, fields) = adds.last();
    assert_eq!((fields.len(), fields[0].control), (1, FieldControl::Slider));
    adds.press_arrow();
    assert_eq!(adds.count(), before + 1, "nothing is added yet");
    let (list, button) = (adds.window.cover().unwrap(), adds.bounds());
    assert_eq!(list.x, button.x, "it stands under the whole button");
    adds.key(Named::Escape);
    assert!(!adds.window.covered());
    assert_eq!(adds.count(), before + 1);
}

/// Every row makes one parameter that has the control, with its path selected for typing, and one undo takes
/// all of it away.
#[test]
fn a_choice_makes_a_parameter_that_has_the_control_as_one_undo() {
    type Has = fn(&[FieldDef]) -> bool;
    fn joint(fields: &[FieldDef]) -> &str {
        fields[0].joint.as_ref().map_or("", |j| j.kind.name())
    }
    let cases: [(&str, usize, Has); 9] = [
        ("Slider", 1, |f| f[0].control == FieldControl::Slider),
        ("Dial", 1, |f| f[0].control == FieldControl::Dial),
        ("Number", 1, |f| f[0].control == FieldControl::NumberBox),
        ("Toggle", 1, |f| f[0].control == FieldControl::Toggle),
        ("Enum", 1, |f| f[0].control == FieldControl::Enum),
        ("XY", 2, |f| joint(f) == "XY"),
        ("Swatch", 3, |f| joint(f) == "Swatch"),
        ("Picker", 3, |f| joint(f) == "Picker"),
        ("Span", 2, |f| joint(f) == "Span"),
    ];
    for (name, values, has) in cases {
        let mut adds = Adds::new();
        let before = adds.window.app.project().clone();
        let count = adds.count();
        adds.press_arrow();
        adds.choose(name);
        assert!(!adds.window.covered(), "{name}");
        assert_eq!(adds.count(), count + 1, "{name}");
        let (path, fields) = adds.last();
        assert_eq!((path.as_str(), fields.len()), ("/param", values), "{name}");
        assert!(has(&fields), "{name}: {fields:?}");
        assert_eq!(adds.window.app.status.message(), None, "{name}");
        adds.window.undo();
        assert_eq!(*adds.window.app.project(), before, "{name}: one undo");
        // The path is what the next keys type.
        let mut adds = Adds::new();
        adds.press_arrow();
        adds.choose(name);
        adds.window.type_text("/new");
        adds.key(Named::Enter);
        assert_eq!(adds.last().0, "/new", "{name}");
    }
}

/// While the button is selected Return adds a slider and Down opens the list; a field that has the keyboard
/// keeps both, and so does a chord.
#[test]
fn it_is_one_stop_by_keyboard() {
    let mut adds = Adds::new();
    let before = adds.count();
    // Escape leaves the button selected.
    adds.press_arrow();
    adds.key(Named::Escape);
    assert!(adds.window.app.control_focus.has(adds.button()));
    adds.window
        .chord(Key::Named(Named::ArrowDown), Modifiers::SHIFT);
    assert!(!adds.window.covered());
    adds.key(Named::ArrowDown);
    assert!(adds.window.covered());
    adds.choose("Dial");
    assert_eq!(adds.count(), before + 1);
    assert_eq!(adds.last().1[0].control, FieldControl::Dial);

    let mut adds = Adds::new();
    adds.press_arrow();
    adds.key(Named::Escape);
    adds.key(Named::Enter);
    assert_eq!(adds.count(), before + 1);
    assert_eq!(adds.last().1[0].control, FieldControl::Slider);
    // The path has the keyboard now, though the button is made the selected control again.
    let button = adds.button();
    adds.window.app.control_focus.claim(button);
    adds.key(Named::ArrowDown);
    assert!(!adds.window.covered());
    assert_eq!(adds.count(), before + 1);
}

/// A menu of the window's own has the keyboard while it is open, whatever control is selected behind it.
#[test]
fn down_is_the_open_menus() {
    let mut adds = Adds::new();
    adds.press_arrow();
    adds.key(Named::Escape);
    let overlay = crate::overlay::Overlay::SectionsMenu;
    adds.window.app.open_overlay(overlay);
    assert!(adds.window.app.control_focus.has(adds.button()));
    adds.key(Named::ArrowDown);
    assert!(!adds.window.covered());
    // With the menu gone the key is the button's again.
    adds.window.app.close_overlay();
    adds.key(Named::ArrowDown);
    assert!(adds.window.covered());
}
