//! The XY pad in the whole window: a hand on it, the keyboard, its two figures, Map Mode and its
//! menu.
use super::super::message_tests::{picture, write};
use super::*;
use crate::control::xy_path::tests as xy_path;
use crate::device_chain::typing_tests::{self, Window};
use crate::map_mode;
use iced::keyboard::{Key, Modifiers, key::Named};
use iced::{Event, Point, Rectangle, mouse};
use qtable_engine::edit::DefinitionEdit;
use qtable_engine::model::{
    AutomationEnvelope, Breakpoint, DeviceId, EntryKey, FieldType, JointLane, JointPress,
    JointRelease, NewDevice, SendMode,
};
use qtable_engine::scheduler::{AutomationState, AutomationValue};

pub(in crate::device_chain::surface_face) fn act(app: &mut App, action: Action) {
    let message = crate::device_chain::Action::Surface(action);
    let _ = crate::update::update(app, Message::Device(message));
}

pub(in crate::device_chain::surface_face) struct Pad {
    pub window: Window,
    pub id: DeviceId,
}

/// A closed Surface with one parameter of `names`, the first two on a pad.
pub(in crate::device_chain::surface_face) fn pad(names: &[&str]) -> Pad {
    let (mut app, id) = typing_tests::device(NewDevice::Surface);
    act(&mut app, Action::Add(id, true));
    let entry = super::super::selected(&app, id).unwrap();
    for at in 0..names.len() {
        if at > 0 {
            let add = DefinitionEdit::AddField {
                entry: entry.clone(),
                value_type: FieldType::Float,
            };
            act(&mut app, Action::Definition(id, add));
        }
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
    let mut pad = Pad {
        window: Window::new(app),
        id,
    };
    pad.set(|_| {});
    pad
}

impl Pad {
    pub fn fields(&self) -> (EntryKey, Vec<FieldDef>) {
        let (_, surface) = surface(&self.window.app, self.id).unwrap();
        let parameter = &surface.parameters()[0];
        (parameter.key.clone(), parameter.fields.clone())
    }
    pub fn define(&mut self, edit: DefinitionEdit) {
        super::super::run_definition(&mut self.window.app, self.id, edit).unwrap();
        // An undo step of its own.
        crate::gesture_steps::boundary(&mut self.window.app);
    }
    /// Its settings, from what a new one has.
    pub fn set(&mut self, change: impl FnOnce(&mut JointControl)) {
        let (entry, fields) = self.fields();
        let mut joint = JointControl::new(JointKind::Xy, 2);
        change(&mut joint);
        self.define(DefinitionEdit::SetFieldJoint {
            entry,
            field: fields[0].key.clone(),
            joint: Some(joint),
        });
    }
    pub fn defaults(&mut self, defaults: [f64; 2]) {
        let (entry, fields) = self.fields();
        for (field, default) in fields.iter().zip(defaults) {
            self.define(DefinitionEdit::SetFieldDefault {
                entry: entry.clone(),
                field: field.key.clone(),
                default: qtable_engine::model::OscArgument::Float(default as f32),
            });
        }
    }
    pub fn draft(&self, at: usize) -> DraftKey {
        DraftKey::Surface(self.id, SurfaceField::Face(true, 0, at))
    }
    pub fn control(&self) -> ControlId {
        ControlId::field_action(View::Track, self.draft(0), PAD)
    }
    pub fn bounds(&self) -> Rectangle {
        self.window.bounds(self.control())
    }
    /// The point `x`, `y` of the way over the pad, y up.
    pub fn point(&self, x: f32, y: f32) -> Point {
        let room = xy_pad::Room::of(self.bounds());
        room.point([f64::from(x), f64::from(y)])
    }
    pub fn hand(&mut self, event: mouse::Event) {
        self.window.event(Event::Mouse(event));
    }
    pub fn to(&mut self, x: f32, y: f32) {
        let position = self.point(x, y);
        self.window.cursor = position;
        self.hand(mouse::Event::CursorMoved { position });
    }
    pub fn press(&mut self, x: f32, y: f32) {
        self.window.rest();
        self.to(x, y);
        self.hand(mouse::Event::ButtonPressed(mouse::Button::Left));
    }
    pub fn let_go(&mut self) {
        self.hand(mouse::Event::ButtonReleased(mouse::Button::Left));
    }
    pub fn reference(&self, at: usize) -> FieldRef {
        let (entry, fields) = self.fields();
        let track = self.window.app.project().device(self.id).unwrap().0.id;
        collapsed::field_ref(track, self.id, &entry, &fields[at].key)
    }
    /// What the set holds for argument `at`, to a hundredth.
    pub fn value(&self, at: usize) -> f64 {
        let value = self.window.app.project().field(&self.reference(at));
        (value.unwrap().value * 100.0).round() / 100.0
    }
    pub fn place(&self) -> [f64; 2] {
        [self.value(0), self.value(1)]
    }
    pub fn close_to(&self, place: [f64; 2]) {
        let [x, y] = self.place();
        let near = (x - place[0]).abs() < 0.011 && (y - place[1]).abs() < 0.011;
        assert!(near, "{:?} and not {place:?}", self.place());
    }
    /// How many undos take the pad back to `place`.
    pub fn undos_to(&mut self, place: [f64; 2]) -> usize {
        for count in 0..20 {
            if self.place() == place {
                return count;
            }
            self.window.undo();
        }
        panic!("no undo came to {place:?}");
    }
    pub fn typed(&self) -> Option<(usize, String)> {
        let (key, text) = self.window.app.device_chain.face.exact.clone()?;
        let at = self.fields().1.iter().position(|f| f.key == key.field)?;
        Some((at, text))
    }
    /// Has its track play a clip of one lane with these points, whose numbers are out of 100.
    pub fn plays(&mut self, points: Vec<Breakpoint>) {
        let clip = captured(self, 0);
        let target = lanes_of(self, clip)[0].target.clone();
        let points = points.into_iter().map(|mut point| {
            for at in 0..2 {
                *point.number_mut(at) /= 100.0;
            }
            point
        });
        let edit = qtable_engine::edit::EnvelopeEdit::SetPoints {
            target,
            points: points.collect(),
        };
        let edit = qtable_engine::edit::ProjectEdit::EditEnvelope {
            track: clip.track,
            slot: clip.slot,
            edit,
        };
        let command = qtable_engine::engine::Command::Edit(edit);
        assert!(crate::edit_actions::run_edit(&mut self.window.app, command));
        self.play(clip);
    }
    pub fn play(&mut self, clip: crate::grid::Selection) {
        let mut tracks = self.window.app.snapshot.tracks.iter_mut();
        let track = tracks.find(|track| track.id == clip.track);
        track.expect("the clip's track").playing_slot = Some(clip.slot);
    }
    pub fn automation(&mut self, states: [Option<(f64, AutomationState, Option<f64>)>; 2]) {
        let states = states.into_iter().enumerate();
        let states = states.filter_map(|(at, state)| Some((at, state?)));
        self.window.app.snapshot.automation = states
            .map(|(at, (value, state, clip))| AutomationValue {
                field: self.reference(at),
                value,
                state,
                clip,
            })
            .collect();
    }
}

#[test]
fn a_press_a_drag_and_the_release_set_both_arguments_as_one_undo_step() {
    let mut pad = pad(&["x", "y"]);
    pad.press(0.5, 0.25);
    pad.close_to([0.5, 0.25]);
    assert!(pad.window.app.control_focus.has(pad.control()));
    pad.to(0.6, 0.4);
    pad.close_to([0.6, 0.4]);
    pad.to(0.75, 0.8);
    pad.let_go();
    pad.close_to([0.75, 0.8]);
    pad.press(0.3, 0.3);
    pad.let_go();
    assert_eq!(pad.undos_to([0.0, 0.0]), 2, "one for each press");
}

#[test]
fn the_pad_on_the_face_plays_in_draw_mode_too() {
    let mut pad = pad(&["x", "y"]);
    pad.window.app.clip_view.editor.draw.on = true;
    pad.press(0.5, 0.25);
    pad.to(0.75, 0.8);
    pad.let_go();
    pad.close_to([0.75, 0.8]);
    assert_eq!(pad.undos_to([0.0, 0.0]), 1);
}

#[test]
fn with_drag_a_press_moves_nothing_and_two_clicks_go_to_the_defaults() {
    let mut pad = pad(&["x", "y"]);
    pad.set(|joint| joint.press = JointPress::Drag);
    pad.defaults([0.25, 0.75]);
    pad.press(0.5, 0.5);
    let start = pad.place();
    pad.to(0.6, 0.6);
    pad.close_to([start[0] + 0.1, (start[1] + 0.1).min(1.0)]);
    pad.let_go();
    pad.window.rest();
    let at = pad.point(0.9, 0.9);
    pad.window.click(at);
    pad.window.click(at);
    assert_eq!(pad.place(), [0.25, 0.75]);
}

#[test]
fn a_press_in_each_corner_is_the_pads_and_not_a_figures() {
    let mut pad = pad(&["x", "y"]);
    for corner in [[1.0, 1.0], [0.0, 0.0], [1.0, 0.0], [0.0, 1.0]] {
        // On the far side of the handle that stands there.
        let bounds = pad.bounds();
        let middle = xy_pad::Room::of(bounds).point(corner);
        let edge = |at: f32, end: f64| at + (xy_pad::MARGIN - 1.5) * (2.0 * end as f32 - 1.0);
        let at = Point::new(edge(middle.x, corner[0]), edge(middle.y, 1.0 - corner[1]));
        assert!(bounds.contains(at));
        pad.window.rest();
        pad.window.click(at);
        assert_eq!(pad.place(), corner);
        assert!(pad.window.app.control_focus.has(pad.control()));
        // Nor does a figure stand over the handle.
        for figure in [0, 1] {
            let id = ControlId::field(View::Track, pad.draft(figure));
            let figure = pad.window.bounds(id);
            let handle = Rectangle::new(middle, Size::ZERO).expand(xy_pad::MARGIN - 1.0);
            assert_eq!(figure.intersection(&handle), None, "{corner:?}");
        }
    }
}

#[test]
fn a_pad_that_springs_goes_home_in_the_same_undo_step() {
    let mut pad = pad(&["x", "y"]);
    pad.defaults([0.5, 0.5]);
    pad.set(|joint| joint.release = JointRelease::Spring);
    pad.press(0.9, 0.3);
    pad.close_to([0.9, 0.3]);
    pad.let_go();
    assert_eq!(pad.place(), [0.5, 0.5]);
    assert_eq!(pad.undos_to([0.0, 0.0]), 1, "the way out and the way home");
}

#[test]
fn an_on_release_pad_moves_under_the_hand_and_sends_when_let_go() {
    let mut pad = pad(&["x", "y"]);
    let (key, _) = pad.fields();
    let mode = SendMode::OnRelease;
    pad.define(DefinitionEdit::SetParameterSendMode { key, mode });
    pad.press(0.5, 0.25);
    pad.to(0.75, 0.75);
    assert_eq!(pad.place(), [0.0, 0.0], "nothing is sent yet");
    let shown = |pad: &Pad, at| {
        parameter_gesture::shown_value(&pad.window.app, &pad.reference(at)).unwrap()
    };
    assert!((shown(&pad, 0) - 0.75).abs() < 0.01 && (shown(&pad, 1) - 0.75).abs() < 0.01);
    pad.let_go();
    pad.close_to([0.75, 0.75]);
}

#[test]
fn the_arrows_step_an_axis_each() {
    let mut pad = pad(&["x", "y"]);
    pad.press(0.5, 0.5);
    pad.let_go();
    let start = pad.place();
    let step = |pad: &mut Pad, key, held| {
        pad.window.chord(Key::Named(key), held);
        pad.place()
    };
    let right = step(&mut pad, Named::ArrowRight, Modifiers::NONE);
    assert_eq!(right, [start[0] + 0.01, start[1]]);
    let up = step(&mut pad, Named::ArrowUp, Modifiers::NONE);
    assert_eq!(up, [start[0] + 0.01, start[1] + 0.01]);
}

#[test]
fn a_number_tab_and_a_number_typed_at_the_pad_name_a_place() {
    let mut pad = pad(&["x", "y"]);
    pad.press(0.5, 0.5);
    pad.let_go();
    let y = pad.value(1);
    pad.window.type_text("0.3");
    assert_eq!(pad.typed(), Some((0, "0.3".into())));
    pad.window.key(Key::Named(Named::Tab));
    assert_eq!(pad.place(), [0.3, y], "X lands alone");
    pad.window.type_text("0.7");
    assert_eq!(pad.typed(), Some((1, "0.7".into())));
    pad.window.key(Key::Named(Named::Enter));
    assert_eq!(pad.place(), [0.3, 0.7]);
    assert_eq!(pad.typed(), None);
    // The pad has kept the keyboard: the next digit is X's again.
    pad.window.type_text("1");
    assert_eq!(pad.typed(), Some((0, "1".into())));
    pad.window.key(Key::Named(Named::Escape));
    assert_eq!((pad.typed(), pad.place()), (None, [0.3, 0.7]));
}

#[test]
fn shift_tab_goes_back_and_a_refused_number_keeps_the_keyboard() {
    let mut pad = pad(&["x", "y"]);
    pad.press(0.5, 0.5);
    pad.let_go();
    pad.window.type_text("0.3");
    pad.window.key(Key::Named(Named::Tab));
    pad.window.type_text("0.7");
    pad.window.chord(Key::Named(Named::Tab), Modifiers::SHIFT);
    pad.window.type_text("0.4");
    assert_eq!(pad.typed(), Some((0, "0.4".into())));
    pad.window.key(Key::Named(Named::Enter));
    assert_eq!(pad.place(), [0.4, 0.7]);
    pad.window.type_text("-");
    pad.window.key(Key::Named(Named::Tab));
    assert_eq!(pad.typed(), Some((0, "-".into())), "no number");
    assert_eq!(pad.place(), [0.4, 0.7]);
}

#[test]
fn a_click_on_a_figure_selects_it_alone() {
    let mut pad = pad(&["x", "y"]);
    pad.press(0.5, 0.5);
    pad.let_go();
    let start = pad.place();
    let y = ControlId::field(View::Track, pad.draft(1));
    pad.window.rest();
    let at = pad.window.bounds(y).center();
    pad.window.click(at);
    assert_eq!(pad.place(), start, "the pad under it took no press");
    assert!(pad.window.app.control_focus.has(y));
    pad.window.key(Key::Named(Named::ArrowUp));
    assert_eq!(pad.place(), [start[0], start[1] + 0.01]);
    pad.window.type_text("0.2");
    pad.window.key(Key::Named(Named::Enter));
    assert_eq!(pad.place(), [start[0], 0.2]);
}

#[test]
fn map_mode_picks_an_axis_by_the_half_and_letters_both() {
    let mut pad = pad(&["x", "y"]);
    map_mode::update(&mut pad.window.app, map_mode::Action::Toggle);
    let axes = [0, 1].map(|at| ControlRef::Argument(pad.reference(at)));
    let marks = map_mode::marks(&pad.window.app);
    assert_eq!(axes.clone().map(|axis| marks[&axis].name), ["X", "Y"]);
    let halves = xy_pad::halves(pad.bounds().size());
    for (half, axis) in halves.into_iter().zip(axes) {
        let b = pad.bounds();
        let at = half.center() + iced::Vector::new(b.x, b.y);
        pad.window.rest();
        pad.window.click(at);
        assert_eq!(pad.window.app.map_mode.selected_control, Some(axis));
    }
    assert_eq!(pad.place(), [0.0, 0.0], "the pad took no press");
}

#[test]
fn map_mode_coming_on_ends_a_drag_and_a_held_arrow_as_letting_go_does() {
    // Its list comes in the Browser's place, or beside a face that had the window's whole width.
    for browser_open in [true, false] {
        let map_mode = |pad: &mut Pad| {
            map_mode::update(&mut pad.window.app, map_mode::Action::Toggle);
        };
        let mut sent = pad(&["x", "y"]);
        sent.window.app.chrome.browser_open = browser_open;
        let (key, _) = sent.fields();
        let mode = SendMode::OnRelease;
        sent.define(DefinitionEdit::SetParameterSendMode { key, mode });
        sent.press(0.5, 0.25);
        sent.to(0.75, 0.75);
        assert_eq!(sent.place(), [0.0, 0.0], "nothing is sent yet");
        map_mode(&mut sent);
        sent.let_go();
        sent.close_to([0.75, 0.75]);
        assert!(sent.window.app.parameter_gesture.is_empty());
        map_mode(&mut sent);
        sent.press(0.75, 0.75);
        sent.let_go();
        let from = sent.place();
        sent.window.hold(Key::Named(Named::ArrowRight));
        assert_eq!(sent.place(), from, "nothing is sent yet");
        map_mode(&mut sent);
        sent.let_go();
        assert_eq!(
            sent.place(),
            [((from[0] + 0.01) * 100.0).round() / 100.0, from[1]]
        );

        let mut sprung = pad(&["x", "y"]);
        sprung.window.app.chrome.browser_open = browser_open;
        sprung.defaults([0.5, 0.5]);
        sprung.set(|joint| joint.release = JointRelease::Spring);
        sprung.press(0.9, 0.3);
        sprung.close_to([0.9, 0.3]);
        map_mode(&mut sprung);
        sprung.let_go();
        assert_eq!(sprung.place(), [0.5, 0.5]);
    }
}

#[test]
fn the_menu_gives_both_arguments_back_to_the_clip() {
    let mut pad = pad(&["x", "y"]);
    let following = |value| Some((value, AutomationState::Following, None));
    let taken = Some((0.5, AutomationState::Overridden, Some(0.9)));
    pad.automation([following(0.5), taken]);
    let both = vec![pad.reference(0), pad.reference(1)];
    let app = &pad.window.app;
    assert_eq!(parameter_gesture::played_with(app, &both[1]), both);
    let entry = crate::info::EntryRef::Parameter(both[0].parameter.clone());
    let subject = Subject::SurfaceField(entry, both[0].field.clone());
    let target = crate::context_menu::MenuTarget::Argument {
        subject,
        revision: app.engine.project_revision(),
    };
    let entries = crate::context_menu::current_entries(app, target);
    let given_back = entries.iter().find_map(|entry| match entry {
        crate::context_menu::Entry::Command {
            message: Message::ReEnableAutomation(fields),
            enabled,
            ..
        } => Some((fields.clone(), *enabled)),
        _ => None,
    });
    assert_eq!(given_back, Some((Some(both), true)));
}

#[test]
fn an_argument_beside_the_pad_keeps_its_own_control() {
    let mut pad = pad(&["x", "y", "radius"]);
    let radius = pad
        .window
        .bounds(ControlId::field(View::Track, pad.draft(2)));
    let b = pad.bounds();
    assert!(radius.x > b.x + b.width, "{radius:?} beside {b:?}");
    pad.window.click(radius.center());
    assert_eq!(pad.place(), [0.0, 0.0]);
    let mut all: Vec<_> = pad.fields().1;
    all.truncate(2);
    assert!(super::super::grid::alone(&all).is_empty());
}

/// The editor's row has room for all that a pad adds to it.
#[test]
fn a_pads_settings_leave_remove_its_width() {
    let mut pad = pad(&["x", "y", "radius"]);
    crate::device_chain::press_fold(&mut pad.window.app, pad.id);
    let widths = [2, 0, 1].map(|at| {
        let part = super::super::display::Part::Argument(pad.fields().1[at].key.clone());
        act(&mut pad.window.app, Action::SelectPart(pad.id, part));
        let mut widget = crate::view::view(&pad.window.app);
        let size = pad.window.size();
        let shown = crate::control_focus::test_registry::rectangles_in(&mut widget, size);
        let remove = |id: &ControlId| format!("{id:?}").contains("\"remove\"");
        let found = shown.iter().find(|(id, _)| remove(id));
        found.expect("Remove is shown").1.width
    });
    assert_eq!(widths, [widths[0]; 3]);
}

#[test]
fn capture_to_clip_writes_both_arguments() {
    let mut pad = pad(&["x", "y"]);
    pad.set(|joint| joint.lane = JointLane::Each);
    pad.press(0.6, 0.7);
    pad.let_go();
    for from in [0, 1] {
        let field = pad.reference(from);
        let _ = crate::update::update(&mut pad.window.app, Message::CaptureToClip(field.clone()));
        let clip = pad.window.app.selection.clip.expect("a new clip");
        let project = pad.window.app.project();
        let clip = project.clip(clip.track, clip.slot).unwrap();
        let lanes = clip.lanes.iter().filter_map(|lane| lane.envelope());
        let held: Vec<_> = lanes
            .map(|e| (e.target.field.clone(), e.points[0].value))
            .collect();
        let expected = [0, 1].map(|at| {
            let field = pad.reference(at);
            (field.field.clone(), project.field(&field).unwrap().value)
        });
        assert_eq!(held, expected, "asked from argument {from}");
    }
}

/// The one lane of a new pad's clip, from what the pad held.
pub(in crate::device_chain::surface_face) fn captured(
    pad: &mut Pad,
    from: usize,
) -> crate::grid::Selection {
    let field = pad.reference(from);
    let _ = crate::update::update(&mut pad.window.app, Message::CaptureToClip(field));
    crate::gesture_steps::boundary(&mut pad.window.app);
    pad.window.app.selection.clip.expect("a new clip")
}

pub(in crate::device_chain::surface_face) fn lanes_of(
    pad: &Pad,
    clip: crate::grid::Selection,
) -> Vec<AutomationEnvelope> {
    let clip = pad.window.app.project().clip(clip.track, clip.slot);
    let lanes = clip.unwrap().lanes.iter();
    lanes.filter_map(|lane| lane.envelope()).cloned().collect()
}

#[test]
fn a_new_pads_clip_holds_both_numbers_in_each_point_of_one_lane() {
    let mut pad = pad(&["x", "y"]);
    pad.press(0.6, 0.7);
    pad.let_go();
    let place = [0, 1].map(|at| {
        let value = pad.window.app.project().field(&pad.reference(at));
        value.unwrap().value
    });
    for from in [0, 1] {
        let clip = captured(&mut pad, from);
        let held = lanes_of(&pad, clip);
        assert_eq!(held.len(), 1, "asked from argument {from}");
        assert_eq!(held[0].target.field, pad.reference(0).field);
        assert_eq!(held[0].points[0].numbers().collect::<Vec<_>>(), place);
    }
}

/// The Lane menu of the editor's pad row, chosen by a hand.
#[test]
fn the_lane_setting_joins_and_parts_a_clips_lanes_in_one_undo_step() {
    let mut pad = pad(&["x", "y"]);
    pad.press(0.6, 0.7);
    pad.let_go();
    let clip = captured(&mut pad, 0);
    crate::device_chain::press_fold(&mut pad.window.app, pad.id);
    let lane = |id: &ControlId| format!("{id:?}").contains("\"lane\"");
    let bounds = |pad: &Pad| {
        let mut widget = crate::view::view(&pad.window.app);
        let size = pad.window.size();
        let shown = crate::control_focus::test_registry::rectangles_in(&mut widget, size);
        shown.into_iter().find(|(id, _)| lane(id)).map(|(_, at)| at)
    };
    let setting = |pad: &Pad| pad.fields().1[0].joint.as_ref().unwrap().lane;
    let one = lanes_of(&pad, clip);
    assert_eq!((setting(&pad), one.len()), (JointLane::One, 1));
    let at = bounds(&pad).expect("the setting is shown").center();
    pad.window.rest();
    pad.window.click(at);
    pad.window.key(Key::Named(Named::ArrowDown));
    pad.window.key(Key::Named(Named::Enter));
    assert_eq!(
        (setting(&pad), lanes_of(&pad, clip).len()),
        (JointLane::Each, 2)
    );
    pad.window.undo();
    assert_eq!(setting(&pad), JointLane::One);
    assert_eq!(lanes_of(&pad, clip), one, "one step");
    // A colour has the same setting, beside its Model.
    let (entry, fields) = pad.fields();
    let kind = JointKind::Colour(qtable_engine::model::ColourControl::new(
        qtable_engine::model::ColourSize::Swatch,
    ));
    pad.define(DefinitionEdit::AddField {
        entry: entry.clone(),
        value_type: FieldType::Float,
    });
    pad.define(DefinitionEdit::SetFieldJoint {
        entry,
        field: fields[0].key.clone(),
        joint: Some(JointControl::new(kind, 3)),
    });
    let before = setting(&pad);
    let at = bounds(&pad).expect("a colour shows it too").center();
    pad.window.rest();
    pad.window.click(at);
    let other = match before {
        JointLane::One => Named::ArrowDown,
        JointLane::Each => Named::ArrowUp,
    };
    pad.window.key(Key::Named(other));
    pad.window.key(Key::Named(Named::Enter));
    assert_ne!(setting(&pad), before);
}

#[test]
fn the_pad_shows_the_path_of_the_clip_that_plays_and_greys_it_once_overridden() {
    let mut pad = pad(&["x", "y"]);
    pad.press(0.2, 0.3);
    pad.let_go();
    let clip = captured(&mut pad, 0);
    let shown = |pad: &Pad| {
        let device = pad.window.app.project().device(pad.id).unwrap().1.clone();
        let axes = [0, 1].map(|at| Some(pad.reference(at)));
        path(&pad.window.app, &device, &axes).map(|(_, overridden)| overridden)
    };
    let drive = |pad: &mut Pad, states: [AutomationState; 2]| {
        pad.automation(states.map(|state| Some((0.2, state, Some(0.2)))));
    };
    use AutomationState::{Following, Overridden};
    drive(&mut pad, [Following; 2]);
    assert_eq!(shown(&pad), None, "nothing plays");
    pad.play(clip);
    assert_eq!(shown(&pad), Some(false));
    for states in [
        [Overridden, Following],
        [Following, Overridden],
        [Overridden; 2],
    ] {
        drive(&mut pad, states);
        assert_eq!(shown(&pad), Some(true), "{states:?}");
    }
    pad.automation([None, None]);
    assert_eq!(shown(&pad), None, "the clip has let go");
    drive(&mut pad, [Following; 2]);
    pad.set(|joint| joint.lane = JointLane::Each);
    assert_eq!(shown(&pad), None, "a lane each has no path");
}

#[test]
fn the_ring_goes_on_along_the_clip_while_a_hand_has_the_pad() {
    let mut pad = pad(&["x", "y"]);
    let mut drawn = |clip: [Option<f64>; 2]| {
        let taken = |clip| Some((0.0, AutomationState::Overridden, clip));
        pad.automation(clip.map(taken));
        super::super::message_tests::drawn(&pad.window.app, pad.id).1
    };
    let without = drawn([None, None]);
    let there = drawn([Some(0.6), Some(0.6)]);
    assert_ne!(there, without);
    assert_ne!(
        drawn([Some(0.4), Some(0.6)]),
        there,
        "it moves with the clip"
    );
}

#[test]
fn the_display_joins_the_two_boxes_over_one_caption() {
    let mut pad = pad(&["Left", "Up", "Size"]);
    crate::device_chain::press_fold(&mut pad.window.app, pad.id);
    let captions = |pad: &Pad| {
        let pieces = super::super::display::shown(&pad.window.app, pad.id)
            .unwrap()
            .pieces;
        let captions = pieces.iter().skip(1).map(|piece| piece.caption.clone());
        captions.collect::<Vec<_>>()
    };
    assert_eq!(captions(&pad), ["Left Up", "", "Size"]);
    // Taken off, each argument has its own again.
    let (entry, fields) = pad.fields();
    pad.define(DefinitionEdit::SetFieldJoint {
        entry,
        field: fields[0].key.clone(),
        joint: None,
    });
    assert_eq!(captions(&pad), ["Left", "Up", "Size"]);
}

/// The Lane setting has the same words for every control that has it, a pad too.
#[test]
fn the_lane_setting_says_one_lane_or_a_lane_each() {
    assert_eq!(
        super::super::definitions::lane_names(),
        ["One lane", "A lane each"]
    );
}

/// Pictures with no window: `QTABLE_FACE_PICTURES=<folder> cargo test -p qtable-gui --features dev-hooks
/// xy_pictures -- --ignored`.
#[test]
#[ignore = "writes pictures into QTABLE_FACE_PICTURES"]
fn xy_pictures() {
    let folder = std::env::var("QTABLE_FACE_PICTURES").expect("a folder");
    let folder = std::path::Path::new(&folder);
    for (theme, name) in [
        (crate::control::LIVE_DARK, "dark"),
        (crate::control::LIVE_LIGHT, "light"),
    ] {
        let draw = |pad: &mut Pad, state: &str| {
            pad.window.app.theme = theme;
            let name = format!("xy-{name}-{state}");
            picture(&pad.window.app, pad.id, folder, &name);
        };
        // The pad as the window has it, with the hand and the keyboard where they are.
        let live = |pad: &mut Pad, state: &str| {
            pad.window.app.theme = theme;
            let b = pad.bounds();
            let window = pad.window.picture(2.0);
            let across = pad.window.size().width as usize * 2;
            let (x, y) = (b.x as usize * 2 - 8, b.y as usize * 2 - 8);
            let size = Size::new(b.width as u32 * 2 + 16, b.height as u32 * 2 + 16);
            let rows = (y..y + size.height as usize).map(|row| (row * across + x) * 4);
            let cut = rows.flat_map(|at| window[at..at + size.width as usize * 4].to_vec());
            write((size, cut.collect()), folder, &format!("xy-{name}-{state}"));
        };
        let mut alone = pad(&["x", "y"]);
        draw(&mut alone, "new");
        alone.press(0.6, 0.7);
        live(&mut alone, "held");
        alone.let_go();
        live(&mut alone, "selected");
        alone.window.type_text("0.3");
        live(&mut alone, "typed");
        alone.window.key(Key::Named(Named::Tab));
        live(&mut alone, "tabbed");
        alone.window.key(Key::Named(Named::Escape));
        // Past the moments in which an edit just sent hides what the engine says.
        std::thread::sleep(std::time::Duration::from_millis(300));
        let state = |value, state, clip| Some((value, state, clip));
        let (following, taken) = (AutomationState::Following, AutomationState::Overridden);
        alone.automation([state(0.3, following, None), state(0.5, following, None)]);
        draw(&mut alone, "driven");
        let clips = [Some(0.25), Some(0.35)];
        alone.automation(clips.map(|clip| state(0.6, taken, clip)));
        draw(&mut alone, "overridden");
        for (points, path) in [
            (xy_path::crossing(), "crossing"),
            (xy_path::back_and_forth(), "back"),
            (xy_path::circle(), "round"),
            (xy_path::two_points(), "two"),
        ] {
            let mut playing = pad(&["x", "y"]);
            playing.plays(points);
            for (state, word) in [(following, "path"), (taken, "path-overridden")] {
                // Only a pad that is taken has a ring where the clip has got to.
                let clip = (state == taken).then_some(0.45);
                playing.automation(
                    [(0.45, clip), (0.55, clip)].map(|(at, clip)| Some((at, state, clip))),
                );
                draw(&mut playing, &format!("{word}-{path}"));
            }
        }
        alone.automation([None, None]);
        alone.set(|joint| joint.release = JointRelease::Spring);
        alone.defaults([0.5, 0.5]);
        draw(&mut alone, "spring");
        let app = &mut alone.window.app;
        map_mode::update(app, map_mode::Action::Toggle);
        draw(&mut alone, "map");
        let app = &mut alone.window.app;
        map_mode::update(app, map_mode::Action::Toggle);
        crate::detail_switch::capture(app, "device-off");
        draw(&mut alone, "off");
        for names in [
            &["x", "y", "radius"][..],
            &["x", "y", "radius", "angle", "size"],
        ] {
            let mut pad = pad(names);
            pad.set(|joint| joint.release = JointRelease::Spring);
            draw(&mut pad, &format!("beside-{}", names.len() - 2));
            crate::device_chain::press_fold(&mut pad.window.app, pad.id);
            for at in 0..3 {
                let key = pad.fields().1[at].key.clone();
                let part = super::super::display::Part::Argument(key);
                act(&mut pad.window.app, Action::SelectPart(pad.id, part));
                draw(&mut pad, &format!("editor-{}-{at}", names.len() - 2));
            }
        }
    }
}

/// The middle of X's figure, and of Y's.
fn figure_middle(pad: &Pad, at: usize) -> Point {
    let id = ControlId::field(View::Track, pad.draft(at));
    pad.window.bounds(id).center()
}

/// A press at `from`, then the pointer to `x`, `y`, still held.
fn drag_from(pad: &mut Pad, from: Point, x: f32, y: f32) {
    pad.window.rest();
    pad.window.cursor = from;
    pad.hand(mouse::Event::CursorMoved { position: from });
    pad.hand(mouse::Event::ButtonPressed(mouse::Button::Left));
    pad.to(x, y);
}

/// Reported 2026-12-30: at 0, 0 with its defaults at a half and Release at Spring, a drag moved X alone,
/// and letting go sent nothing home. It had begun beside the handle, on X's figure.
#[test]
fn a_drag_from_beside_the_handle_at_the_least_of_both_ranges_moves_both_and_springs() {
    for press in [JointPress::Jump, JointPress::Drag] {
        for beside in [0.0, 6.0, 14.0, 30.0] {
            let mut pad = pad(&["x", "y"]);
            pad.press(0.0, 0.0);
            pad.let_go();
            pad.defaults([0.5, 0.5]);
            pad.set(|joint| {
                joint.press = press;
                joint.release = JointRelease::Spring;
            });
            assert_eq!(pad.place(), [0.0, 0.0], "new defaults move nothing");
            let from = pad.point(0.0, 0.0) + iced::Vector::new(beside, 0.0);
            drag_from(&mut pad, from, 0.7, 0.6);
            let [x, y] = pad.place();
            assert!(x > 0.35 && y > 0.55, "{press:?} {beside}: {:?}", [x, y]);
            pad.let_go();
            assert_eq!(pad.place(), [0.5, 0.5], "{press:?} {beside}");
        }
    }
}

#[test]
fn a_drag_from_either_figure_plays_the_pad_and_a_click_with_a_tremor_selects_the_figure() {
    for press in [JointPress::Jump, JointPress::Drag] {
        for at in [0, 1] {
            let mut pad = pad(&["x", "y"]);
            pad.set(|joint| joint.press = press);
            pad.press(0.5, 0.5);
            pad.to(0.6, 0.6);
            pad.let_go();
            let start = pad.place();
            let figure = figure_middle(&pad, at);
            pad.window.rest();
            pad.window.cursor = figure;
            pad.hand(mouse::Event::CursorMoved { position: figure });
            pad.hand(mouse::Event::ButtonPressed(mouse::Button::Left));
            let position = figure + iced::Vector::new(1.0, -1.0);
            pad.window.cursor = position;
            pad.hand(mouse::Event::CursorMoved { position });
            pad.let_go();
            assert_eq!(pad.place(), start, "a click moves nothing");
            let id = ControlId::field(View::Track, pad.draft(at));
            assert!(pad.window.app.control_focus.has(id));
            pad.window.type_text("0.2");
            assert_eq!(pad.typed(), Some((at, "0.2".into())));
            pad.window.key(Key::Named(Named::Escape));
            // On the pad again, so the figure isn't selected.
            pad.press(0.5, 0.5);
            pad.to(0.8, 0.6);
            pad.let_go();
            let start = pad.place();
            let figure = figure_middle(&pad, at);
            drag_from(&mut pad, figure, 0.55, 0.8);
            let [x, y] = pad.place();
            assert!(x != start[0] && y != start[1], "{press:?} {at}: both move");
            if press == JointPress::Jump {
                pad.close_to([0.55, 0.8]);
            }
            pad.let_go();
            assert!(pad.window.app.control_focus.has(pad.control()));
            assert_eq!(pad.typed(), None);
        }
    }
}

#[test]
fn two_clicks_on_a_figure_reset_its_own_argument() {
    for press in [JointPress::Jump, JointPress::Drag] {
        for at in [0, 1] {
            let mut pad = pad(&["x", "y"]);
            pad.defaults([0.25, 0.75]);
            pad.press(0.5, 0.5);
            pad.to(0.6, 0.6);
            pad.let_go();
            pad.set(|joint| joint.press = press);
            let mut expected = pad.place();
            expected[at] = [0.25, 0.75][at];
            let figure = figure_middle(&pad, at);
            pad.window.rest();
            pad.window.click(figure);
            pad.window.click(figure);
            assert_eq!(pad.place(), expected, "{press:?} {at}");
        }
    }
}
