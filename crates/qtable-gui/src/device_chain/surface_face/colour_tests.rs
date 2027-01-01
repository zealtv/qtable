//! The colour in the whole window: a hand on each part, the popup with its figures, the chips and their
//! menu, what goes out in each form, and the editor's choices.
use super::super::definitions::{joint_names, model_names};
use super::super::message_tests::{drawn, picture, write};
use super::*;
use crate::device_chain::typing_tests::{self, Window};
use crate::map_mode;
use iced::keyboard::{Key, Modifiers, key::Named};
use iced::{Event, Point, mouse};
use qtable_engine::model::{
    ColourModel, DeviceId, EntryKey, FieldType, JointLane, JointReach, NewDevice, SendMode,
};
use qtable_engine::scheduler::{AutomationState, AutomationValue};

const RGB: [&str; 3] = ["red", "green", "blue"];

fn act(app: &mut App, action: Action) {
    let message = crate::device_chain::Action::Surface(action);
    let _ = crate::update::update(app, Message::Device(message));
}

struct Glow {
    window: Window,
    id: DeviceId,
}

/// A closed Surface with one parameter of the arguments `names`.
fn arguments(names: &[&str]) -> Glow {
    let (mut app, id) = typing_tests::device(NewDevice::Surface);
    act(&mut app, Action::Add(id, true));
    let entry = super::super::selected(&app, id).unwrap();
    for _ in 1..names.len() {
        let add = DefinitionEdit::AddField {
            entry: entry.clone(),
            value_type: FieldType::Float,
        };
        act(&mut app, Action::Definition(id, add));
    }
    for (at, name) in names.iter().enumerate() {
        let field = SurfaceField::Definition(at, crate::drafts::DefinitionField::Name);
        let key = DraftKey::Surface(id, field);
        act(&mut app, Action::Draft(key, (*name).into()));
        act(&mut app, Action::Submit(key));
    }
    if app.project().device(id).unwrap().1.expanded {
        crate::device_chain::press_fold(&mut app, id);
    }
    crate::gesture_steps::boundary(&mut app);
    Glow {
        window: Window::new(app),
        id,
    }
}

/// One whose first three arguments or, for `rgba`, four of them are a colour.
fn glow(size: ColourSize, model: ColourModel, takes: usize, names: &[&str]) -> Glow {
    let mut glow = arguments(names);
    glow.joint(|joint| {
        joint.kind = JointKind::Colour(ColourControl {
            model,
            ..ColourControl::new(size)
        });
        joint.takes = JointReach::Arguments(takes);
    });
    glow
}

/// One whose only argument is a whole colour: an OSC colour, or its hex text.
fn whole(value_type: FieldType, size: ColourSize) -> Glow {
    let mut glow = arguments(&["colour"]);
    let (entry, fields) = glow.fields();
    glow.define(DefinitionEdit::SetFieldType {
        entry: entry.clone(),
        field: fields[0].key.clone(),
        value_type,
    });
    let of_size = |joint: &JointControl| match joint.kind {
        JointKind::Colour(colour) => colour.size == size,
        _ => false,
    };
    let choices = super::super::definitions::joint_choices(&glow.fields().1, 0);
    glow.define(DefinitionEdit::SetFieldJoint {
        entry,
        field: fields[0].key.clone(),
        joint: choices.into_iter().find(of_size),
    });
    glow
}

fn swatch() -> Glow {
    glow(ColourSize::Swatch, ColourModel::Rgb, 3, &RGB)
}

fn picker() -> Glow {
    glow(ColourSize::Picker, ColourModel::Rgb, 3, &RGB)
}

impl Glow {
    fn fields(&self) -> (EntryKey, Vec<FieldDef>) {
        let (_, surface) = surface(&self.window.app, self.id).unwrap();
        let parameter = &surface.parameters()[0];
        (parameter.key.clone(), parameter.fields.clone())
    }
    fn define(&mut self, edit: DefinitionEdit) {
        super::super::run_definition(&mut self.window.app, self.id, edit).unwrap();
        // An undo step of its own.
        crate::gesture_steps::boundary(&mut self.window.app);
    }
    fn joint(&mut self, change: impl FnOnce(&mut JointControl)) {
        let (entry, fields) = self.fields();
        let kind = JointKind::Colour(ColourControl::new(ColourSize::Swatch));
        let mut joint = (fields[0].joint.clone()).unwrap_or_else(|| JointControl::new(kind, 3));
        change(&mut joint);
        self.define(DefinitionEdit::SetFieldJoint {
            entry,
            field: fields[0].key.clone(),
            joint: Some(joint),
        });
    }
    /// Its arguments as whole numbers up to 255.
    fn bytes(&mut self) {
        let (entry, fields) = self.fields();
        for field in fields {
            let (entry, field) = (entry.clone(), field.key);
            self.define(DefinitionEdit::SetFieldType {
                entry: entry.clone(),
                field: field.clone(),
                value_type: FieldType::Int,
            });
            self.define(DefinitionEdit::SetFieldRange {
                entry,
                field,
                range: Some([0.0, 255.0]),
            });
        }
    }
    fn defaults(&mut self, defaults: [f32; 3]) {
        let (entry, fields) = self.fields();
        for (field, default) in fields.iter().zip(defaults) {
            self.define(DefinitionEdit::SetFieldDefault {
                entry: entry.clone(),
                field: field.key.clone(),
                default: qtable_engine::model::OscArgument::Float(default),
            });
        }
    }
    fn key(&self) -> FaceField {
        let (entry, fields) = self.fields();
        FaceField {
            device: self.id,
            entry,
            field: fields[0].key.clone(),
            parameter: true,
        }
    }
    fn control(&self, name: &'static str) -> ControlId {
        let draft = DraftKey::Surface(self.id, SurfaceField::Face(true, 0, 0));
        ControlId::field_action(View::Track, draft, name)
    }
    fn figure(&self, figure: ColourFigure) -> ControlId {
        ControlId::field(View::Track, figure.draft(self.id))
    }
    /// The point `x`, `y` of the way over the part `name`, y up.
    fn point(&self, name: &'static str, x: f32, y: f32) -> Point {
        let b = self.window.bounds(self.control(name));
        Point::new(b.x + x * b.width, b.y + (1.0 - y) * b.height)
    }
    fn hand(&mut self, event: mouse::Event) {
        self.window.event(Event::Mouse(event));
    }
    fn to(&mut self, position: Point) {
        self.window.cursor = position;
        self.hand(mouse::Event::CursorMoved { position });
    }
    fn press(&mut self, at: Point) {
        self.window.rest();
        self.to(at);
        self.hand(mouse::Event::ButtonPressed(mouse::Button::Left));
    }
    fn let_go(&mut self) {
        self.hand(mouse::Event::ButtonReleased(mouse::Button::Left));
    }
    /// The handle of the part `name`, the field's or the brightness strip's.
    fn grip(&self, name: &'static str) -> Point {
        let (colour, b) = (self.colour(), self.window.bounds(self.control(name)));
        let at = if name.ends_with("colour") {
            self.point(name, (colour.hue / 360.0) as f32, colour.saturation as f32)
        } else {
            self.point(name, colour.brightness as f32, 0.5)
        };
        // It stands whole at every edge.
        let inside = |at: f32, from: f32, size: f32| {
            let edge = 5.0_f32.min(size / 2.0);
            at.clamp(from + edge, from + size - edge)
        };
        Point::new(inside(at.x, b.x, b.width), inside(at.y, b.y, b.height))
    }
    /// Drags the handle of the part `name` by `x` and `y` of its size.
    fn drag(&mut self, name: &'static str, x: f32, y: f32) {
        let (from, b) = (self.grip(name), self.window.bounds(self.control(name)));
        self.press(from);
        self.to(Point::new(from.x + x * b.width, from.y - y * b.height));
        self.let_go();
    }
    fn click(&mut self, at: Point) {
        self.window.rest();
        self.window.click(at);
    }
    fn chip(&self, name: &'static str, place: usize) -> Point {
        let b = self.window.bounds(self.control(name));
        crate::control::colour::chips(b)[place].center()
    }
    fn open(&mut self) {
        self.click(self.point(BAR, 0.5, 0.5));
        assert!(self.popup(), "the bar opens the picker");
    }
    fn popup(&self) -> bool {
        matches!(self.window.app.overlay, Some(Overlay::Picker(_)))
    }
    fn reference(&self, at: usize) -> FieldRef {
        let (entry, fields) = self.fields();
        let track = self.window.app.project().device(self.id).unwrap().0.id;
        collapsed::field_ref(track, self.id, &entry, &fields[at].key)
    }
    /// What the set holds for each argument, to a hundredth.
    fn values(&self) -> Vec<f64> {
        let held = |at| self.window.app.project().field(&self.reference(at));
        let count = self.fields().1.len();
        let values = (0..count).map(|at| held(at).unwrap().value);
        values.map(|v| (v * 100.0).round() / 100.0).collect()
    }
    fn colour(&self) -> PickedColour {
        let app = &self.window.app;
        find(app, &self.key()).unwrap().colour(app)
    }
    /// Hue in whole degrees, then saturation and brightness to a hundredth.
    fn hsb(&self) -> [f64; 3] {
        let colour = self.colour();
        let part = |value: f64| (value * 100.0).round() / 100.0;
        [
            colour.hue.round(),
            part(colour.saturation),
            part(colour.brightness),
        ]
    }
    fn palette(&self) -> Vec<Option<PickedColour>> {
        self.fields().1[0].joint.clone().unwrap().palette
    }
    /// How many undos take the arguments back to `values`.
    fn undos_to(&mut self, values: &[f64]) -> usize {
        for count in 0..20 {
            if self.values() == values {
                return count;
            }
            self.window.undo();
        }
        panic!("no undo came to {values:?}");
    }
    fn automation(&mut self, states: &[(f64, AutomationState, Option<f64>)]) {
        let states = states.iter().enumerate();
        self.window.app.snapshot.automation = states
            .map(|(at, &(value, state, clip))| AutomationValue {
                field: self.reference(at),
                value,
                state,
                clip,
            })
            .collect();
    }
    fn type_in(&mut self, figure: ColourFigure, text: &str) {
        self.window.rest();
        let at = self.window.bounds(self.figure(figure)).center();
        // A click selects a number; a second one, a word.
        self.window.click(at);
        if figure == ColourFigure::Hex {
            self.window.click(at);
        }
        self.window.type_text(text);
    }
}

#[test]
fn a_chip_sets_the_whole_colour_as_one_undo_step() {
    let mut glow = swatch();
    let orange = glow.chip(ON_FACE.chips, 1);
    glow.click(orange);
    assert_eq!(glow.values(), [1.0, 0.53, 0.0]);
    assert_eq!(glow.hsb(), [32.0, 1.0, 1.0]);
    assert!(
        glow.window
            .app
            .control_focus
            .has(glow.control(ON_FACE.chips))
    );
    let white = glow.chip(ON_FACE.chips, 7);
    glow.click(white);
    assert_eq!(glow.values(), [1.0, 1.0, 1.0]);
    assert_eq!(glow.undos_to(&[0.0, 0.0, 0.0]), 2, "one for each press");
}

#[test]
fn a_drag_of_a_handle_moves_it_from_where_the_colour_is() {
    let mut glow = picker();
    let green = glow.chip(ON_FACE.chips, 3);
    glow.click(green);
    let before = glow.values();
    let [hue, saturation, brightness] = glow.hsb();
    // A press on a handle moves nothing.
    for part in &ON_FACE.parts[..2] {
        let handle = glow.grip(part);
        glow.press(handle);
        glow.let_go();
        assert_eq!(glow.values(), before);
    }
    glow.drag(ON_FACE.parts[0], 0.25, -0.5);
    let moved = glow.hsb();
    assert!((moved[0] - (hue + 90.0)).abs() <= 1.0, "{moved:?}");
    assert!((moved[1] - (saturation - 0.5)).abs() < 0.02, "{moved:?}");
    assert_eq!(moved[2], brightness);
    glow.drag(ON_FACE.parts[1], -0.4, 0.0);
    let dimmed = glow.hsb();
    assert_eq!(dimmed[..2], moved[..2]);
    assert!((dimmed[2] - (brightness - 0.4)).abs() < 0.02, "{dimmed:?}");
    assert_eq!(glow.undos_to(&before), 2, "one for each drag");
}

/// On the face and in the bar's popup alike.
#[test]
fn a_press_on_the_field_or_a_strip_takes_the_colour_there_and_with_its_drag_is_one_undo_step() {
    for (make, parts) in [
        (picker as fn() -> Glow, &ON_FACE.parts),
        (swatch, &IN_POPUP.parts),
    ] {
        let mut glow = make();
        let green = glow.chip(ON_FACE.chips, 3);
        glow.click(green);
        if parts == &IN_POPUP.parts {
            glow.open();
        }
        let before = glow.values();
        let close = |glow: &Glow, wanted: [f64; 3]| {
            let now = glow.hsb();
            let by = |at: usize| (now[at] - wanted[at]).abs();
            assert!(by(0) <= 2.0 && by(1) < 0.02 && by(2) < 0.02, "{now:?}");
        };
        let [_, _, brightness] = glow.hsb();
        let place = glow.point(parts[0], 0.75, 0.4);
        glow.click(place);
        close(&glow, [270.0, 0.4, brightness]);
        assert_eq!(glow.undos_to(&before), 1, "a press alone");
        glow.press(place);
        for x in [0.6, 0.5, 0.25] {
            glow.to(glow.point(parts[0], x, 0.8));
        }
        glow.let_go();
        close(&glow, [90.0, 0.8, brightness]);
        assert_eq!(glow.undos_to(&before), 1, "a press and its drag");
        let [hue, saturation, _] = glow.hsb();
        glow.click(glow.point(parts[1], 0.3, 0.5));
        close(&glow, [hue, saturation, 0.3]);
        assert_eq!(glow.undos_to(&before), 1);
    }
}

/// The first press takes the colour there, and the second the default.
#[test]
fn a_double_click_on_the_field_brings_the_default() {
    let mut glow = picker();
    let green = glow.chip(ON_FACE.chips, 3);
    glow.click(green);
    let place = glow.point(ON_FACE.parts[0], 0.75, 0.4);
    let before = glow.values();
    glow.click(place);
    glow.window.click(place);
    assert_eq!(glow.values(), [0.0, 0.0, 0.0]);
    assert_eq!(glow.undos_to(&before), 2, "one for each press");
}

#[test]
fn black_keeps_its_hue_and_white_its_saturation() {
    let mut glow = picker();
    let violet = glow.chip(ON_FACE.chips, 6);
    glow.click(violet);
    let start = glow.hsb();
    glow.drag(ON_FACE.parts[1], -1.2, 0.0);
    assert_eq!(glow.values(), [0.0, 0.0, 0.0]);
    assert_eq!(glow.hsb(), [start[0], start[1], 0.0]);
    glow.drag(ON_FACE.parts[1], 1.2, 0.0);
    assert_eq!(glow.hsb(), start);
    // The same by way of white.
    glow.drag(ON_FACE.parts[0], 0.0, -1.2);
    assert_eq!(glow.values(), [1.0, 1.0, 1.0]);
    assert_eq!(glow.hsb(), [start[0], 0.0, 1.0]);
}

#[test]
fn it_goes_out_as_floats_as_bytes_and_as_hue_saturation_and_brightness() {
    let sent = |glow: &mut Glow| {
        let orange = glow.chip(ON_FACE.chips, 1);
        glow.click(orange);
        glow.values()
    };
    assert_eq!(sent(&mut swatch()), [1.0, 0.53, 0.0]);
    let mut bytes = swatch();
    bytes.bytes();
    assert_eq!(sent(&mut bytes), [255.0, 136.0, 0.0]);
    let mut hsv = glow(ColourSize::Swatch, ColourModel::Hsv, 3, &["h", "s", "v"]);
    assert_eq!(sent(&mut hsv), [0.09, 1.0, 1.0]);
    let names = [&RGB[..], &["alpha"]].concat();
    let mut clear = glow(ColourSize::Swatch, ColourModel::Rgb, 4, &names);
    assert_eq!(sent(&mut clear), [1.0, 0.53, 0.0, 1.0]);
}

#[test]
fn a_slow_drag_over_bytes_loses_nothing_to_their_steps() {
    let mut glow = glow(ColourSize::Picker, ColourModel::Rgb, 3, &RGB);
    glow.bytes();
    let dim = PickedColour::new(200.0, 0.5, 0.1);
    let key = glow.key();
    act(
        &mut glow.window.app,
        Action::Pick(key, Picked::Release(dim)),
    );
    let field = ON_FACE.parts[0];
    glow.press(glow.point(field, 0.2, 0.5));
    for step in 1..=50 {
        glow.to(glow.point(field, 0.2 + 0.005 * step as f32, 0.5));
    }
    glow.let_go();
    let [hue, saturation, brightness] = glow.hsb();
    assert!((hue - 162.0).abs() <= 2.0, "{hue}");
    assert_eq!([saturation, brightness], [0.5, 0.1]);
}

#[test]
fn a_hand_takes_every_argument_from_the_clip_also_one_it_leaves_as_it_is() {
    let mut glow = swatch();
    let red = glow.chip(ON_FACE.chips, 0);
    glow.click(red);
    let chip = Action::Chip(glow.key(), Chipped::Take(0, true));
    let state = |value| (value, AutomationState::Following, None);
    std::thread::sleep(std::time::Duration::from_millis(300));
    glow.automation(&[state(0.2), state(0.0), state(0.0)]);
    act(&mut glow.window.app, chip);
    let now = std::time::Instant::now();
    let gesture = &glow.window.app.parameter_gesture;
    for at in 0..3 {
        assert!(gesture.just_submitted(&glow.reference(at), now), "{at}");
    }
}

#[test]
fn on_release_the_colour_moves_under_the_hand_and_goes_when_let_go() {
    let mut glow = picker();
    let (key, _) = glow.fields();
    let mode = SendMode::OnRelease;
    glow.define(DefinitionEdit::SetParameterSendMode { key, mode });
    glow.press(glow.point(ON_FACE.parts[1], 0.1, 0.5));
    glow.to(glow.point(ON_FACE.parts[1], 0.6, 0.5));
    assert_eq!(glow.values(), [0.0, 0.0, 0.0], "nothing is sent yet");
    assert_eq!(glow.hsb()[2], 0.6);
    glow.let_go();
    assert_eq!(glow.values(), [0.6, 0.6, 0.6]);
}

#[test]
fn map_mode_coming_on_ends_a_drag_and_a_held_arrow_as_letting_go_does() {
    // Its list comes in the Browser's place, or beside a face that had the window's whole width.
    for browser_open in [true, false] {
        let mut glow = picker();
        glow.window.app.chrome.browser_open = browser_open;
        let (key, _) = glow.fields();
        let mode = SendMode::OnRelease;
        glow.define(DefinitionEdit::SetParameterSendMode { key, mode });
        let strip = ON_FACE.parts[1];
        glow.press(glow.point(strip, 0.1, 0.5));
        glow.to(glow.point(strip, 0.6, 0.5));
        assert_eq!(glow.values(), [0.0, 0.0, 0.0], "nothing is sent yet");
        glow.map_mode(map_mode::Action::Toggle);
        glow.let_go();
        assert_eq!(glow.values(), [0.6, 0.6, 0.6]);
        assert!(glow.window.app.parameter_gesture.is_empty());
        glow.map_mode(map_mode::Action::Toggle);
        glow.click(glow.point(strip, 0.5, 0.5));
        glow.window.hold(Key::Named(Named::ArrowUp));
        assert_eq!(glow.values(), [0.5, 0.5, 0.5], "nothing is sent yet");
        glow.map_mode(map_mode::Action::Toggle);
        glow.let_go();
        assert_eq!(glow.values(), [0.51, 0.51, 0.51]);
    }
}

#[test]
fn the_arrows_step_the_part_that_is_selected() {
    let mut glow = picker();
    let red = glow.chip(ON_FACE.chips, 0);
    glow.click(red);
    glow.click(glow.grip(ON_FACE.parts[0]));
    glow.window.key(Key::Named(Named::ArrowLeft));
    assert_eq!(glow.hsb(), [356.0, 1.0, 1.0], "round the wheel");
    glow.window.key(Key::Named(Named::ArrowDown));
    assert_eq!(glow.hsb(), [356.0, 0.99, 1.0]);
    glow.click(glow.grip(ON_FACE.parts[1]));
    glow.window.key(Key::Named(Named::ArrowDown));
    assert_eq!(glow.hsb(), [356.0, 0.99, 0.99]);
    // A digit opens nothing.
    glow.window.type_text("5");
    assert_eq!(glow.hsb(), [356.0, 0.99, 0.99]);
    let app = &glow.window.app;
    assert!(app.device_chain.face.exact.is_none() && app.pending_field.is_none());
}

#[test]
fn the_arrows_go_along_the_chips_past_an_empty_one() {
    let mut glow = swatch();
    glow.joint(|joint| joint.palette[1] = None);
    let red = glow.chip(ON_FACE.chips, 0);
    glow.click(red);
    glow.window.key(Key::Named(Named::ArrowRight));
    assert_eq!(glow.hsb(), [55.0, 0.9, 1.0]);
    glow.window.key(Key::Named(Named::ArrowRight));
    assert_eq!(glow.hsb()[0], 130.0);
    glow.window.key(Key::Named(Named::ArrowLeft));
    assert_eq!(glow.hsb()[0], 55.0);
}

#[test]
fn a_double_click_takes_the_whole_colour_to_its_default() {
    let mut glow = picker();
    glow.defaults([0.25, 0.5, 0.75]);
    let red = glow.chip(ON_FACE.chips, 0);
    glow.click(red);
    glow.window.rest();
    let strip = glow.point(ON_FACE.parts[1], 0.5, 0.5);
    glow.window.click(strip);
    glow.window.click(strip);
    assert_eq!(glow.values(), [0.25, 0.5, 0.75]);
}

#[test]
fn an_empty_chip_takes_the_colour_of_now_and_the_menu_replaces_and_empties_one() {
    let mut glow = swatch();
    glow.joint(|joint| joint.palette[4] = None);
    let orange = glow.chip(ON_FACE.chips, 1);
    glow.click(orange);
    let values = glow.values();
    let at = |glow: &Glow, place| glow.chip(ON_FACE.chips, place);
    let empty = at(&glow, 4);
    glow.click(empty);
    let kept = |glow: &Glow, place: usize| glow.palette()[place].map(|c| c.hue.round());
    assert_eq!(kept(&glow, 4), Some(32.0));
    let last = at(&glow, 7);
    glow.window.choose_in_menu(last, "Replace with this colour");
    assert_eq!(kept(&glow, 7), Some(32.0));
    glow.window.choose_in_menu(orange, "Remove");
    assert_eq!(kept(&glow, 1), None);
    assert_eq!(glow.values(), values, "no chip that changes sets anything");
}

#[test]
fn a_chip_has_the_menu_of_the_control_under_its_own_two_rows() {
    let mut glow = swatch();
    let label = |entry: &context_menu::Entry| match entry {
        context_menu::Entry::Command { label, .. } => *label,
        _ => "",
    };
    let labels = |glow: &Glow| -> Vec<_> {
        let target = glow.window.app.menu_target().unwrap();
        let entries = context_menu::current_entries(&glow.window.app, target);
        entries.iter().map(label).collect()
    };
    let chip = glow.chip(ON_FACE.chips, 2);
    glow.window.click_with(chip, mouse::Button::Right);
    let of_chip = labels(&glow);
    glow.window.key(Key::Named(Named::Escape));
    let bar = glow.point(BAR, 0.5, 0.5);
    glow.window.click_with(bar, mouse::Button::Right);
    let of_bar = labels(&glow);
    assert_eq!(of_chip[..3], ["Replace with this colour", "Remove", ""]);
    assert_eq!(of_chip[3..], of_bar);
    assert_eq!(of_bar[0], "Re-Enable Automation");
}

#[test]
fn the_popup_opens_on_the_bar_and_closes_by_escape_and_by_a_press_outside() {
    let mut glow = swatch();
    let red = glow.chip(ON_FACE.chips, 0);
    glow.click(red);
    glow.open();
    let field = glow.window.bounds(glow.control(IN_POPUP.parts[0]));
    assert_eq!((field.width, field.height), (214.0, FIELD));
    glow.drag(IN_POPUP.parts[0], 0.25, 0.0);
    assert!((glow.hsb()[0] - 90.0).abs() <= 1.0, "{:?}", glow.hsb());
    let blue = glow.chip(IN_POPUP.chips, 5);
    glow.click(blue);
    assert_eq!(glow.hsb()[0], 235.0);
    assert!(glow.popup(), "it stays open under the hand");
    glow.window.key(Key::Named(Named::Escape));
    assert!(!glow.popup());
    assert!(glow.window.app.control_focus.has(glow.control(BAR)));
    glow.open();
    glow.click(Point::new(500.0, 200.0));
    assert!(!glow.popup());
}

#[test]
fn the_figures_go_by_tab_and_return_sets() {
    let mut glow = swatch();
    let red = glow.chip(ON_FACE.chips, 0);
    glow.click(red);
    glow.open();
    glow.type_in(ColourFigure::Hue, "120");
    assert_eq!(glow.hsb()[0], 0.0, "it waits");
    glow.window.key(Key::Named(Named::Tab));
    assert_eq!(glow.hsb(), [120.0, 1.0, 1.0]);
    glow.window.type_text("0.5");
    glow.window.key(Key::Named(Named::Tab));
    glow.window.type_text("0.8");
    glow.window.key(Key::Named(Named::Enter));
    assert_eq!(glow.hsb(), [120.0, 0.5, 0.8]);
    glow.type_in(ColourFigure::Hex, "#0088ff");
    glow.window.key(Key::Named(Named::Enter));
    assert_eq!(glow.values(), [0.0, 0.53, 1.0]);
    // From the last back to the first, and the other way with Shift.
    glow.type_in(ColourFigure::Hex, "ff0000");
    glow.window.key(Key::Named(Named::Tab));
    let focus = |glow: &Glow, figure| glow.window.app.control_focus.has(glow.figure(figure));
    assert!(focus(&glow, ColourFigure::Hue));
    glow.window.chord(Key::Named(Named::Tab), Modifiers::SHIFT);
    assert!(focus(&glow, ColourFigure::Hex));
    assert!(glow.popup());
}

#[test]
fn escape_drops_what_is_typed_and_a_press_outside_lands_it() {
    let mut glow = swatch();
    let red = glow.chip(ON_FACE.chips, 0);
    glow.click(red);
    glow.open();
    glow.type_in(ColourFigure::Hue, "120");
    glow.window.key(Key::Named(Named::Escape));
    assert!(!glow.popup());
    assert_eq!(glow.hsb()[0], 0.0);
    assert!(glow.window.app.drafts.values.is_empty());
    glow.open();
    glow.type_in(ColourFigure::Hue, "120");
    glow.click(Point::new(500.0, 200.0));
    assert!(!glow.popup());
    assert_eq!(glow.hsb()[0], 120.0);
}

#[test]
fn what_is_typed_goes_with_a_popup_that_an_edit_closes() {
    let mut glow = swatch();
    let red = glow.chip(ON_FACE.chips, 0);
    glow.click(red);
    glow.open();
    glow.type_in(ColourFigure::Hue, "120");
    // The control turns into the picker itself, by an edit that no press here made.
    glow.joint(|joint| {
        joint.kind = JointKind::Colour(ColourControl::new(ColourSize::Picker));
    });
    glow.window.app.validate_overlay();
    assert!(!glow.popup());
    assert!(glow.window.app.drafts.values.is_empty());
    assert_eq!(glow.window.app.pending_field, None);
    assert_eq!(glow.hsb()[0], 0.0);
}

#[test]
fn a_figure_that_can_not_be_read_shows_the_colour_again() {
    let mut glow = swatch();
    let red = glow.chip(ON_FACE.chips, 0);
    glow.click(red);
    glow.open();
    glow.type_in(ColourFigure::Hex, "12zz");
    glow.window.key(Key::Named(Named::Tab));
    assert_eq!(glow.values(), [1.0, 0.0, 0.0]);
    assert!(glow.window.app.drafts.values.is_empty());
    let said = glow.window.app.status.message().unwrap_or_default();
    assert!(
        said.contains("Hex") && said.contains("six hex digits"),
        "{said}"
    );
}

#[test]
fn what_is_typed_reads_back_as_the_figure_and_leaves_the_rest() {
    let start = PickedColour {
        alpha: 0.5,
        ..PickedColour::new(200.0, 0.5, 0.8)
    };
    let set = |figure, text| typed(figure, text, start).unwrap();
    for (figure, text) in [
        (ColourFigure::Hue, "32°"),
        (ColourFigure::Saturation, "0.25"),
        (ColourFigure::Brightness, "1.00"),
        (ColourFigure::Hex, "12AB9F"),
    ] {
        let colour = set(figure, text);
        assert_eq!(reads(figure, colour), text);
        assert_eq!(colour.alpha, 0.5);
    }
    assert_eq!(set(ColourFigure::Hue, "400").hue, 360.0);
    assert_eq!(set(ColourFigure::Hex, "808080").hue, 200.0);
    let black = set(ColourFigure::Hex, "000000");
    assert_eq!((black.hue, black.saturation), (200.0, 0.5));
    for text in ["", "FFF", "+12345", "é23456"] {
        assert!(typed(ColourFigure::Hex, text, start).is_err(), "{text}");
    }
}

/// Learns the control picked in Map Mode, or plays the set out of it.
fn midi(app: &mut App, bytes: [u8; 3]) {
    app.remote.ingress.push(
        qtable_remote::Endpoint::Keyboard,
        qtable_remote::Input::Midi(bytes.to_vec().into()),
    );
    let _ = crate::update::update(app, Message::Remote(crate::remote::Action::Wake));
}

impl Glow {
    fn handle(&self, handle: Handle) -> ControlRef {
        ControlRef::Handle {
            control: self.reference(0),
            handle,
        }
    }
    fn map_mode(&mut self, action: map_mode::Action) {
        map_mode::update(&mut self.window.app, action);
    }
    /// Maps what stands at `at` on the face to the message `bytes`. The face stands elsewhere in Map Mode,
    /// beside the list.
    fn learn(&mut self, at: impl Fn(&Self) -> Point, bytes: [u8; 3]) {
        self.map_mode(map_mode::Action::Toggle);
        self.click(at(self));
        midi(&mut self.window.app, bytes);
        self.map_mode(map_mode::Action::Toggle);
    }
}

/// The whole colour the set holds in the one argument.
fn held(glow: &Glow) -> String {
    let value = glow.window.app.project().field(&glow.reference(0));
    qtable_engine::model::Rgba::of_number(value.unwrap().value).to_string()
}

#[test]
fn one_argument_holds_the_whole_colour_under_the_same_hands() {
    for value_type in [FieldType::Colour, FieldType::String] {
        let mut small = whole(value_type, ColourSize::Swatch);
        assert_eq!(held(&small), "#000000");
        small.click(small.chip(ON_FACE.chips, 1));
        assert_eq!(held(&small), "#FF8800");
        small.open();
        small.type_in(ColourFigure::Hex, "00FF80");
        small.window.key(Key::Named(Named::Enter));
        assert_eq!(held(&small), "#00FF80");

        let mut large = whole(value_type, ColourSize::Picker);
        large.click(large.chip(ON_FACE.chips, 1));
        let start = large.hsb();
        large.drag(ON_FACE.parts[1], -0.5, 0.0);
        let dimmed = large.hsb();
        assert!((dimmed[2] - (start[2] - 0.5)).abs() < 0.02, "{dimmed:?}");
        large.window.undo();
        assert_eq!(held(&large), "#FF8800", "a drag is one step");
        // Down to black and up again it is the same orange.
        large.drag(ON_FACE.parts[1], -1.2, 0.0);
        assert_eq!(held(&large), "#000000");
        large.drag(ON_FACE.parts[1], 1.2, 0.0);
        assert_eq!(large.hsb(), start);
    }
}

#[test]
fn one_argument_has_alpha_where_its_value_says_it() {
    let alpha = |glow: &Glow| {
        let key = glow.key();
        find(&glow.window.app, &key).unwrap().has_alpha()
    };
    let mut colour = whole(FieldType::Colour, ColourSize::Picker);
    assert!(alpha(&colour));
    colour.drag(ON_FACE.parts[2], -0.5, 0.0);
    let sent = held(&colour);
    assert!(sent.len() == 9 && sent.starts_with("#000000"), "{sent}");

    let mut hex = whole(FieldType::String, ColourSize::Picker);
    assert!(!alpha(&hex));
    hex.joint(|joint| {
        if let JointKind::Colour(colour) = &mut joint.kind {
            colour.alpha = true;
        }
    });
    assert!(alpha(&hex));
}

#[test]
fn map_mode_has_the_parts_of_a_colour_in_one_argument_but_not_its_alpha() {
    for size in [ColourSize::Swatch, ColourSize::Picker] {
        let mut glow = whole(FieldType::Colour, size);
        glow.map_mode(map_mode::Action::Toggle);
        let marks = map_mode::marks(&glow.window.app);
        for (at, handle) in Handle::COLOUR.into_iter().enumerate() {
            let (name, part, x, y) = cells(size)[at];
            let x = if size == ColourSize::Swatch {
                x * 4.0 / 3.0
            } else {
                x
            };
            let control = glow.handle(handle);
            assert_eq!(marks[&control].name, name);
            glow.click(glow.point(part, x, y));
            assert_eq!(glow.window.app.map_mode.selected_control, Some(control));
        }
        assert!(!marks.contains_key(&ControlRef::Argument(glow.reference(0))));
    }
}

#[test]
fn the_control_menu_offers_a_whole_colour_its_two_sizes_only() {
    use super::super::definitions::{control_names, joint_names};
    let glow = whole(FieldType::Colour, ColourSize::Swatch);
    assert_eq!(
        control_names(&glow.fields().1, 0, true),
        ["Swatch", "Picker"]
    );
    let glow = whole(FieldType::String, ColourSize::Swatch);
    let fields = glow.fields().1;
    assert_eq!(joint_names(&fields, 0), ["Swatch", "Picker"]);
    let names = control_names(&fields, 0, true);
    assert_eq!(names, ["Enum", "Swatch", "Picker", "Variable"]);
    let mut event = fields[0].clone();
    event.joint = None;
    event.value_type = FieldType::Colour;
    assert_eq!(control_names(&[event], 0, false), ["Text"]);
}

/// The editor of a colour in one argument has its Default as text, a sentence on what it sends, and for
/// hex text the choice of six or eight digits.
#[test]
fn the_editor_of_a_whole_colour_says_what_it_sends() {
    for (value_type, digits) in [(FieldType::Colour, false), (FieldType::String, true)] {
        let mut glow = whole(value_type, ColourSize::Swatch);
        crate::device_chain::press_fold(&mut glow.window.app, glow.id);
        let part = super::super::display::Part::Argument(glow.fields().1[0].key.clone());
        act(&mut glow.window.app, Action::SelectPart(glow.id, part));
        let mut widget = crate::view::view(&glow.window.app);
        let size = glow.window.size();
        let shown: Vec<(ControlId, _)> =
            crate::control_focus::test_registry::rectangles_in(&mut widget, size);
        let has = |name: &str| shown.iter().any(|(id, _)| format!("{id:?}").contains(name));
        assert_eq!(has("\"hex\""), digits, "{value_type:?}");
        assert!(!has("\"model\"") && !has("\"lane\""), "{value_type:?}");
        drop(widget);
        let field = SurfaceField::Definition(0, crate::drafts::DefinitionField::Default);
        let key = DraftKey::Surface(glow.id, field);
        act(&mut glow.window.app, Action::Draft(key, "#0088FF".into()));
        act(&mut glow.window.app, Action::Submit(key));
        let default = glow.fields().1[0].default_value();
        let default = qtable_engine::model::Rgba::of_number(default);
        assert_eq!(default.to_string(), "#0088FF");
        act(&mut glow.window.app, Action::Draft(key, "orange".into()));
        act(&mut glow.window.app, Action::Submit(key));
        assert!(glow.window.app.drafts.errors.contains_key(&key));
    }
}

/// An event's colour is hex text on its face.
#[test]
fn an_events_colour_is_typed_on_its_face() {
    let (mut app, id) = typing_tests::device(NewDevice::Surface);
    act(&mut app, Action::Add(id, false));
    let entry = super::super::selected(&app, id).unwrap();
    let value_type = FieldType::Colour;
    let add = DefinitionEdit::AddField {
        entry: entry.clone(),
        value_type,
    };
    act(&mut app, Action::Definition(id, add));
    let of = |app: &App| {
        let (_, surface) = surface(app, id).unwrap();
        surface.events()[0].fields[0].clone()
    };
    let key = FaceField {
        device: id,
        entry,
        field: of(&app).key,
        parameter: false,
    };
    let type_in = |app: &mut App, text: &str| {
        act(app, Action::Exact(key.clone(), text.into()));
        act(app, Action::CommitExact(key.clone()));
    };
    let held = |app: &App| {
        let (_, surface) = surface(app, id).unwrap();
        let sent = surface.current_argument(&key.entry, &of(app));
        crate::control::argument_text(&sent)
    };
    type_in(&mut app, "ff8800");
    assert_eq!(held(&app), "#FF8800");
    type_in(&mut app, "#0088ff80");
    assert_eq!(held(&app), "#0088FF80");
    type_in(&mut app, "blue");
    assert_eq!(held(&app), "#0088FF80");
    let said = app.status.message().unwrap();
    assert!(said.contains("six or eight hex digits"), "{said}");
}

/// Where Map Mode has each part of a colour on the face, by the name its cell shows.
fn cells(size: ColourSize) -> [(&'static str, &'static str, f32, f32); 4] {
    let [field, brightness, alpha] = ON_FACE.parts;
    match size {
        ColourSize::Swatch => [
            ("H", BAR, 0.125, 0.5),
            ("S", BAR, 0.375, 0.5),
            ("B", BAR, 0.625, 0.5),
            ("A", BAR, 0.875, 0.5),
        ],
        ColourSize::Picker => [
            ("Hue", field, 0.5, 0.75),
            ("Saturation", field, 0.5, 0.25),
            ("Brightness", brightness, 0.5, 0.5),
            ("Alpha", alpha, 0.5, 0.5),
        ],
    }
}

#[test]
fn map_mode_has_a_cell_for_each_part_and_each_chip() {
    let rgba = [&RGB[..], &["alpha"]].concat();
    for size in [ColourSize::Swatch, ColourSize::Picker] {
        for model in [ColourModel::Rgb, ColourModel::Hsv] {
            let mut glow = glow(size, model, 4, &rgba);
            glow.joint(|joint| joint.palette[4] = None);
            glow.map_mode(map_mode::Action::Toggle);
            let marks = map_mode::marks(&glow.window.app);
            let [hue, saturation, brightness] = Handle::COLOUR.map(|h| glow.handle(h));
            // Alpha is an argument, and the others are parts of the colour under either model.
            let alpha = ControlRef::Argument(glow.reference(3));
            let parts = [hue, saturation, brightness, alpha];
            for (control, (name, part, x, y)) in parts.into_iter().zip(cells(size)) {
                assert_eq!(marks[&control].name, name);
                glow.click(glow.point(part, x, y));
                assert_eq!(glow.window.app.map_mode.selected_control, Some(control));
            }
            // Every place of the palette, also the one that is empty.
            for place in 0..PALETTE_COLOURS {
                glow.click(glow.chip(ON_FACE.chips, place));
                let chip = glow.handle(Handle::Chip(place as u8));
                assert_eq!(glow.window.app.map_mode.selected_control, Some(chip));
            }
            assert!(!glow.popup());
            assert_eq!(glow.values(), [0.0; 4], "nothing took a press");
            assert_eq!(glow.palette()[4], None);
        }
    }
}

/// An empty chip is nothing but its edge, and black is nearly the ground of a dark popup.
#[test]
fn empty_chips_and_a_black_picker_stand_out_from_the_face_and_from_the_popup() {
    use crate::control::{LIVE_DARK, LIVE_LIGHT};
    for (theme, on_face) in [(LIVE_DARK, 1.4), (LIVE_LIGHT, 3.0)] {
        let (mut glow, empty) = (swatch(), 4);
        glow.joint(|joint| joint.palette[empty] = None);
        glow.window.app.theme = theme;
        let black = Picked::Release(PickedColour::new(0.0, 1.0, 0.0));
        let key = glow.key();
        act(&mut glow.window.app, Action::Pick(key, black));
        glow.open();
        glow.window.rest();
        for (names, least) in [(ON_FACE, on_face), (IN_POPUP, 3.0)] {
            let chips = glow.window.bounds(glow.control(names.chips));
            let chip = crate::control::colour::chips(chips)[empty];
            let edge = glow.window.edge_contrast(chip, 0.5);
            assert!(edge >= least, "{}: {edge} of {least}", names.chips);
        }
        for part in &IN_POPUP.parts[..2] {
            let bounds = glow.window.bounds(glow.control(part));
            let edge = glow.window.edge_contrast(bounds, 0.3);
            assert!(edge >= 3.0, "{part}: {edge}");
        }
    }
}

/// Map Mode's colour, blue or red, is the cell's, whatever colour was picked under it.
#[test]
fn a_cell_has_map_modes_own_colour_over_any_colour() {
    for theme in [crate::control::LIVE_DARK, crate::control::LIVE_LIGHT] {
        for (mode, ink) in [
            (map_mode::Action::Toggle, theme.learn_midi),
            (map_mode::Action::ToggleKey, theme.learn_key),
        ] {
            let mut glow = swatch();
            glow.window.app.theme = theme;
            glow.click(glow.chip(ON_FACE.chips, 3));
            glow.map_mode(mode);
            // Beside the letter, on each side of the bar; then the red, the green and the white chip.
            let bar = [0.05, 0.95].map(|x| glow.point(BAR, x, 0.2));
            let chips = [0, 3, 7].map(|at| glow.chip(ON_FACE.chips, at));
            let pixels = glow.window.picture(1.0);
            let width = glow.window.size().width as usize;
            for at in bar.into_iter().chain(chips) {
                let from = (at.y as usize * width + at.x as usize) * 4;
                let ink = [ink.r, ink.g, ink.b].map(|part| part * 255.0);
                for (shown, ink) in pixels[from..from + 3].iter().zip(ink) {
                    let off = (f32::from(*shown) - ink).abs();
                    assert!(off <= 45.0, "{off} off {ink} at {at:?}");
                }
            }
        }
    }
}

#[test]
fn a_learned_part_and_a_learned_chip_play_the_colour() {
    for size in [ColourSize::Swatch, ColourSize::Picker] {
        let mut glow = glow(size, ColourModel::Rgb, 3, &RGB);
        // Three cells here: there is no alpha.
        let three = |x: f32| {
            if size == ColourSize::Swatch {
                x * 4.0 / 3.0
            } else {
                x
            }
        };
        for (at, (_, part, x, y)) in cells(size).into_iter().take(3).enumerate() {
            let place = |glow: &Glow| glow.point(part, three(x), y);
            glow.learn(place, [0xb0, 20 + at as u8, 1]);
        }
        glow.learn(|glow| glow.chip(ON_FACE.chips, 3), [0x90, 36, 100]);
        let app = &mut glow.window.app;
        assert_eq!(app.project().mappings.len(), 4);
        assert_eq!(app.project().mappings[0].max, 360.0);
        let list: Vec<_> = map_mode::shown(app).map(|(_, shown)| shown.label).collect();
        let named = ["Hue", "Saturation", "Brightness", "Chip 4"];
        assert!(
            list.iter().zip(named).all(|(l, name)| l.ends_with(name)),
            "{list:?}"
        );
        midi(app, [0x90, 36, 100]);
        assert_eq!(glow.hsb(), [130.0, 0.85, 0.9]);
        midi(&mut glow.window.app, [0xb0, 20, 127]);
        midi(&mut glow.window.app, [0xb0, 21, 127]);
        assert_eq!(glow.hsb(), [360.0, 1.0, 0.9]);
        // One colour in the app: the controller goes on from a hand's, and a hand from its.
        midi(&mut glow.window.app, [0xb0, 22, 0]);
        midi(&mut glow.window.app, [0xb0, 20, 64]);
        assert_eq!(glow.values(), [0.0; 3]);
        assert_eq!(
            glow.hsb(),
            [181.0, 1.0, 0.0],
            "black, and its hue still turns"
        );
        let key = glow.key();
        let hand = Action::Pick(key, Picked::Release(PickedColour::new(300.0, 1.0, 0.0)));
        act(&mut glow.window.app, hand);
        midi(&mut glow.window.app, [0xb0, 22, 127]);
        assert_eq!(glow.values(), [1.0, 0.0, 1.0]);
    }
}

#[test]
fn a_sweep_of_a_part_is_one_undo_step() {
    let mut glow = swatch();
    glow.learn(|glow| glow.point(BAR, 0.1, 0.5), [0xb0, 20, 1]);
    let red = Action::Pick(
        glow.key(),
        Picked::Release(PickedColour::new(0.0, 1.0, 1.0)),
    );
    act(&mut glow.window.app, red);
    crate::gesture_steps::boundary(&mut glow.window.app);
    for value in [10, 30, 64, 85] {
        midi(&mut glow.window.app, [0xb0, 20, value]);
    }
    assert_eq!(glow.hsb()[0], 241.0);
    glow.window.undo();
    assert_eq!(glow.values(), [1.0, 0.0, 0.0]);
    assert_eq!(glow.window.app.project().mappings.len(), 1);
}

/// The face has no cell for red once red is part of a colour. A mapping to it plays on, and stands in the
/// list, where it can be removed.
#[test]
fn a_mapping_to_red_can_still_be_removed_from_the_list() {
    let mut glow = swatch();
    let red = ControlRef::Argument(glow.reference(0));
    let app = &mut glow.window.app;
    let add = qtable_engine::edit::MappingEdit::Add {
        source: qtable_engine::model::Source::Midi(qtable_engine::model::MidiSource {
            channel: 1,
            message: qtable_engine::model::MidiMessage::Cc(9),
        }),
        control: red.clone(),
        min: 0.0,
        max: 1.0,
    };
    run(app, ProjectEdit::EditMapping(add)).unwrap();
    midi(app, [0xb0, 9, 127]);
    assert_eq!(glow.values(), [1.0, 0.0, 0.0]);
    glow.map_mode(map_mode::Action::Toggle);
    let marks = map_mode::marks(&glow.window.app);
    assert_eq!(marks[&red].name, "", "no cell of the face is red's");
    let shown: Vec<_> = map_mode::shown(&glow.window.app)
        .map(|(row, control)| (row.id, control.label))
        .collect();
    let [(row, label)] = &shown[..] else {
        panic!("{shown:?}");
    };
    assert!(label.ends_with("red"), "{label}");
    glow.map_mode(map_mode::Action::SelectRow(*row));
    let delete = Key::Named(Named::Delete);
    let action = map_mode::keyboard(&glow.window.app, &delete, Modifiers::empty(), true);
    glow.map_mode(action.expect("Delete is the list's"));
    assert!(glow.window.app.project().mappings.is_empty());
}

#[test]
fn the_lamp_of_a_clip_stands_in_a_dark_ring_on_any_colour() {
    for size in [ColourSize::Swatch, ColourSize::Picker] {
        let mut glow = glow(size, ColourModel::Rgb, 3, &RGB);
        let key = glow.key();
        let orange = Picked::Release(PickedColour::new(32.0, 1.0, 1.0));
        act(&mut glow.window.app, Action::Pick(key, orange));
        std::thread::sleep(std::time::Duration::from_millis(300));
        let mut black = |states: &[(f64, AutomationState, Option<f64>)]| {
            glow.automation(states);
            let (_, pixels) = drawn(&glow.window.app, glow.id);
            pixels.chunks(4).filter(|p| p[..3] == [0, 0, 0]).count()
        };
        let still = black(&[]);
        let following = |value| (value, AutomationState::Following, None);
        let driven = black(&[following(1.0), following(136.0 / 255.0), following(0.0)]);
        assert!(driven > still, "{size:?}: {driven} and {still}");
    }
}

#[test]
fn a_swatch_shows_the_clip_that_goes_on_under_a_hand() {
    for size in [ColourSize::Swatch, ColourSize::Picker] {
        let mut glow = glow(size, ColourModel::Rgb, 3, &RGB);
        let mut shown = |clip: Option<f64>| {
            let taken = |clip| (0.0, AutomationState::Overridden, clip);
            glow.automation(&[taken(clip), taken(Some(0.0)), taken(Some(0.4))]);
            drawn(&glow.window.app, glow.id).1
        };
        assert_ne!(shown(Some(0.9)), shown(Some(0.3)), "{size:?}");
    }
}

/// By one lane, whose points hold the colour, as three arguments and a point's four numbers.
#[test]
fn a_picker_draws_the_route_of_the_clip_that_plays_and_keeps_it_under_a_hand() {
    let mut glow = picker();
    let field = glow.reference(0);
    let _ = crate::update::update(&mut glow.window.app, Message::CaptureToClip(field));
    let clip = glow.window.app.selection.clip.expect("a new clip");
    let course = |glow: &Glow| {
        let app = &glow.window.app;
        find(app, &glow.key()).unwrap().course(app)
    };
    let following = |value| (value, AutomationState::Following, None);
    glow.automation(&[following(1.0), following(0.5), following(0.0)]);
    assert_eq!(course(&glow), None, "nothing plays");
    let mut tracks = glow.window.app.snapshot.tracks.iter_mut();
    let track = tracks.find(|track| track.id == clip.track).unwrap();
    track.playing_slot = Some(clip.slot);
    let shown = course(&glow).expect("the lane that plays");
    assert_eq!(shown.points.len(), 1);
    assert_eq!(shown.points[0].numbers().len(), 4);
    // A hand's colour stands on the field, and the clip's own goes on beside it, along the route.
    let taken = |clip| (0.0, AutomationState::Overridden, Some(clip));
    glow.automation(&[taken(1.0), taken(0.5), taken(0.0)]);
    assert_eq!(course(&glow), Some(shown));
    let app = &glow.window.app;
    let found = find(app, &glow.key()).unwrap();
    let goes_on = found.clip(app, found.colour(app)).unwrap();
    assert_eq!((goes_on.hue.round(), goes_on.brightness), (30.0, 1.0));
    glow.automation(&[]);
    assert_eq!(course(&glow), None, "the clip has let go");
    glow.joint(|joint| joint.lane = JointLane::Each);
    glow.automation(&[following(1.0), following(0.5), following(0.0)]);
    assert_eq!(course(&glow), None, "a lane each has no route");
}

#[test]
fn the_control_menu_offers_both_sizes_and_the_model_adds_alpha() {
    let names = [&RGB[..], &["dimmer"]].concat();
    let mut glow = glow(ColourSize::Swatch, ColourModel::Hsv, 3, &names);
    let fields = glow.fields().1;
    assert_eq!(joint_names(&fields, 0), ["XY", "Swatch", "Picker", "Span"]);
    assert_eq!(
        joint_names(&fields, 2),
        ["XY", "Span"],
        "two are left from there"
    );
    assert_eq!(model_names(&fields, 0), ["RGB", "RGBA", "HSV", "HSVA"]);
    assert_eq!(model_names(&fields[..3], 0), ["RGB", "HSV"]);
    // The other size keeps what the colour is.
    glow.joint(|joint| joint.palette[0] = None);
    let fields = glow.fields().1;
    let choices = super::super::definitions::joint_choices(&fields, 0);
    let stored = fields[0].joint.as_ref().unwrap();
    assert_eq!(&choices[1], stored);
    let larger = JointKind::Colour(ColourControl {
        model: ColourModel::Hsv,
        ..ColourControl::new(ColourSize::Picker)
    });
    assert_eq!(choices[2].kind, larger);
    assert_eq!(choices[2].palette, stored.palette);
    // The dimmer keeps its own slider.
    let dimmer = DraftKey::Surface(glow.id, SurfaceField::Face(true, 0, 3));
    glow.window.bounds(ControlId::field(View::Track, dimmer));
}

/// The editor's row has room for all that a colour adds to it.
#[test]
fn the_model_leaves_remove_its_width() {
    let names = [&RGB[..], &["dimmer"]].concat();
    let mut glow = glow(ColourSize::Swatch, ColourModel::Rgb, 3, &names);
    crate::device_chain::press_fold(&mut glow.window.app, glow.id);
    let widths = [3, 0, 2].map(|at| {
        let part = super::super::display::Part::Argument(glow.fields().1[at].key.clone());
        act(&mut glow.window.app, Action::SelectPart(glow.id, part));
        let mut widget = crate::view::view(&glow.window.app);
        let size = glow.window.size();
        let shown = crate::control_focus::test_registry::rectangles_in(&mut widget, size);
        let remove = |id: &ControlId| format!("{id:?}").contains("\"remove\"");
        let found = shown.iter().find(|(id, _)| remove(id));
        found.expect("Remove is shown").1.width
    });
    assert_eq!(widths, [widths[0]; 3]);
}

/// Pictures with no window: `QTABLE_FACE_PICTURES=<folder> cargo test -p qtable-gui --features dev-hooks
/// colour_pictures -- --ignored`.
#[test]
#[ignore = "writes pictures into QTABLE_FACE_PICTURES"]
fn colour_pictures() {
    let folder = std::env::var("QTABLE_FACE_PICTURES").expect("a folder");
    let folder = std::path::Path::new(&folder);
    for (theme, name) in [
        (crate::control::LIVE_DARK, "dark"),
        (crate::control::LIVE_LIGHT, "light"),
    ] {
        for (size, kind) in [
            (ColourSize::Swatch, "swatch"),
            (ColourSize::Picker, "picker"),
        ] {
            let draw = |glow: &mut Glow, state: &str| {
                glow.window.app.theme = theme;
                let name = format!("{kind}-{name}-{state}");
                picture(&glow.window.app, glow.id, folder, &name);
            };
            let whole = |glow: &mut Glow, state: &str| {
                glow.window.app.theme = theme;
                let Size { width, height } = glow.window.size();
                let shown = glow.window.picture(2.0);
                let size = Size::new(width as u32 * 2, height as u32 * 2);
                write((size, shown), folder, &format!("{kind}-{name}-{state}"));
            };
            let pick = |glow: &mut Glow, colour| {
                let key = glow.key();
                let picked = Action::Pick(key, Picked::Release(colour));
                act(&mut glow.window.app, picked);
            };
            let mut alone = glow(size, ColourModel::Rgb, 3, &RGB);
            draw(&mut alone, "new");
            pick(&mut alone, PickedColour::new(32.0, 1.0, 1.0));
            draw(&mut alone, "hand");
            pick(&mut alone, PickedColour::new(210.0, 0.6, 0.7));
            draw(&mut alone, "between");
            let orange = alone.chip(ON_FACE.chips, 1);
            alone.click(orange);
            whole(&mut alone, "chip-selected");
            if size == ColourSize::Swatch {
                alone.open();
                whole(&mut alone, "popup");
                alone.type_in(ColourFigure::Hue, "120");
                whole(&mut alone, "popup-typed");
                alone.window.key(Key::Named(Named::Escape));
            } else {
                alone.click(alone.point(ON_FACE.parts[0], 0.5, 0.5));
                whole(&mut alone, "field-selected");
            }
            // Past the moments in which an edit just sent hides what the engine says.
            std::thread::sleep(std::time::Duration::from_millis(300));
            let following = |value| (value, AutomationState::Following, None);
            alone.automation(&[following(1.0), following(0.36), following(0.0)]);
            draw(&mut alone, "driven");
            let taken = |clip| (0.0, AutomationState::Overridden, Some(clip));
            alone.automation(&[taken(0.2), taken(0.4), taken(0.9)]);
            draw(&mut alone, "overridden");
            alone.automation(&[]);
            alone.joint(|joint| joint.palette[4] = None);
            draw(&mut alone, "empty-chip");
            alone.map_mode(map_mode::Action::Toggle);
            draw(&mut alone, "map");
            alone.map_mode(map_mode::Action::Toggle);
            // A controller on each part and, as in the design's figure, a white key on each chip.
            for (at, (_, part, x, y)) in cells(size).into_iter().take(3).enumerate() {
                let x = if size == ColourSize::Swatch {
                    x * 4.0 / 3.0
                } else {
                    x
                };
                alone.learn(|glow| glow.point(part, x, y), [0xb0, 20 + at as u8, 1]);
            }
            for (place, note) in [36, 38, 40, 41, 43, 45, 47, 48].into_iter().enumerate() {
                alone.learn(|glow| glow.chip(ON_FACE.chips, place), [0x90, note, 100]);
            }
            alone.map_mode(map_mode::Action::Toggle);
            draw(&mut alone, "mapped");
            whole(&mut alone, "mapped-list");
            alone.map_mode(map_mode::Action::ToggleKey);
            draw(&mut alone, "map-keys");
            alone.map_mode(map_mode::Action::ToggleKey);
            crate::detail_switch::capture(&mut alone.window.app, "device-off");
            draw(&mut alone, "off");
            let clear = [&RGB[..], &["alpha"]].concat();
            let mut clear = glow(size, ColourModel::Rgb, 4, &clear);
            let half = PickedColour {
                alpha: 0.5,
                ..PickedColour::new(32.0, 1.0, 1.0)
            };
            pick(&mut clear, half);
            draw(&mut clear, "alpha");
            if size == ColourSize::Swatch {
                clear.open();
                whole(&mut clear, "popup-alpha");
                clear.window.app.close_overlay();
            }
            // Beside other parameters: a swatch in one row, alone and with a slider of its own.
            for names in [&RGB[..], &[&RGB[..], &["dimmer"]].concat()] {
                let mut rows = glow(size, ColourModel::Rgb, 3, names);
                pick(&mut rows, PickedColour::new(32.0, 1.0, 1.0));
                let id = rows.id;
                for _ in 2..names.len() {
                    act(&mut rows.window.app, Action::Add(id, true));
                }
                if rows.window.app.project().device(id).unwrap().1.expanded {
                    crate::device_chain::press_fold(&mut rows.window.app, id);
                }
                draw(&mut rows, &format!("row-{}", names.len()));
            }
            for others in [&["dimmer"][..], &["dimmer", "strobe", "zoom"]] {
                let names = [&RGB[..], others].concat();
                let mut beside = glow(size, ColourModel::Rgb, 3, &names);
                pick(&mut beside, PickedColour::new(190.0, 1.0, 1.0));
                draw(&mut beside, &format!("beside-{}", others.len()));
                crate::device_chain::press_fold(&mut beside.window.app, beside.id);
                for at in [0, 1, 3] {
                    let key = beside.fields().1[at].key.clone();
                    let part = super::super::display::Part::Argument(key);
                    act(&mut beside.window.app, Action::SelectPart(beside.id, part));
                    draw(&mut beside, &format!("editor-{}-{at}", others.len()));
                }
            }
        }
    }
}

/// A press on a strip's handle that wobbles up and down leaves the colour to the clip that plays it.
#[test]
fn a_wobble_on_a_strips_handle_takes_nothing_from_the_clip() {
    let strip = ON_FACE.parts[1];
    for (across, takes) in [(0.0, false), (8.0, true)] {
        let mut glow = picker();
        // What made the control counts as sent until then.
        std::thread::sleep(std::time::Duration::from_millis(300));
        // The engine's own report, which knows no clip, comes with every event.
        let clip = |glow: &mut Glow| {
            let state = |value| (value, AutomationState::Following, None);
            glow.automation(&[state(0.6), state(0.3), state(0.3)]);
            assert_eq!(glow.hsb(), [0.0, 0.5, 0.6], "the clip's colour");
        };
        let sent = |glow: &Glow| {
            let gesture = &glow.window.app.parameter_gesture;
            let now = std::time::Instant::now();
            [0, 1, 2].map(|at| gesture.just_submitted(&glow.reference(at), now))
        };
        clip(&mut glow);
        let from = glow.grip(strip);
        glow.to(from);
        clip(&mut glow);
        glow.hand(mouse::Event::ButtonPressed(mouse::Button::Left));
        assert_eq!(sent(&glow), [false; 3], "a press on the handle");
        clip(&mut glow);
        glow.to(Point::new(from.x + across, from.y - 3.0));
        assert_eq!(sent(&glow), [takes; 3], "{across} across");
        glow.let_go();
        assert_eq!(glow.values() != [0.0; 3], takes, "{across} across");
    }
}
