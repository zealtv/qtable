//! The `{ }` on the title of an event or parameter whose arguments take a variable, drawn as the
//! window draws it, and what the Info View says of the entry (decided 2026-12-23).
use super::super::capture::shipped_preset;
use super::*;
use crate::control::LIVE_DARK;
use crate::control::device_layout::VARIABLE_MARK;
use crate::control_focus::View;
use crate::drafts::ControlId;
use crate::info::{EntryRef, Id, Subject, follow_lines};
use crate::messages::Message;
use crate::style::detail;
use iced::advanced::renderer::Headless;
use iced::advanced::widget::{Operation, Tree};
use iced::advanced::{Layout, layout, mouse, renderer};
use iced::{Color, Rectangle, Size};
use qtable_engine::engine::Engine;
use qtable_engine::model::{
    DeviceRef, FieldRef, NewDevice, ParameterKey, ParameterRef, TARGET_PATH,
};
use qtable_engine::scheduler::{AutomationState, AutomationValue};

fn new_app() -> App {
    let mut app = App::new(
        Engine::new(crate::files::new_project()).unwrap(),
        "120".into(),
        None,
    );
    let track = app.project().tracks[0].id;
    let _ = crate::update::update(
        &mut app,
        Message::Grid(crate::grid::Action::SelectTrack(track, false)),
    );
    app
}

/// A shipped AbletonOSC preset on a new set's track, its Output turned from Live.
fn preset(name: &str, expanded: bool) -> (App, DeviceId) {
    let mut app = new_app();
    let track = app.project().tracks[0].id;
    let device = shipped_preset(&mut app, track, name);
    fold(&mut app, device, expanded);
    (app, device)
}

fn fold(app: &mut App, device: DeviceId, expanded: bool) {
    edit(app, ProjectEdit::SetDeviceExpanded { device, expanded });
}

fn edit(app: &mut App, edit: ProjectEdit) {
    assert!(crate::edit_actions::run_edit(app, Command::Edit(edit)));
}

fn act(app: &mut App, action: Action) {
    let message = crate::device_chain::Action::Surface(action);
    let _ = crate::update::update(app, Message::Device(message));
}

fn type_in(app: &mut App, id: DeviceId, field: SurfaceField, text: &str) {
    let key = DraftKey::Surface(id, field);
    act(app, Action::Draft(key, text.into()));
    act(app, Action::Submit(key));
}

fn variable(app: &App, id: DeviceId, name: &str) -> VariableKey {
    let (_, surface) = surface(app, id).unwrap();
    surface.instance.variable_named(name).unwrap().key.clone()
}

const DRAWN: Size = Size::new(3000.0, 200.0);

/// A device as the window draws it: its texts with their places, and its pixels.
struct Drawn {
    texts: Vec<(String, Rectangle)>,
    controls: Vec<(ControlId, Rectangle)>,
    pixels: Vec<u8>,
}

fn draw(app: &App, id: DeviceId) -> Drawn {
    struct Texts(Vec<(String, Rectangle)>);
    impl Operation for Texts {
        fn text(&mut self, _: Option<&iced::widget::Id>, bounds: Rectangle, text: &str) {
            self.0.push((text.to_owned(), bounds));
        }
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
            operate(self);
        }
    }
    let device = app.project().device(id).unwrap().1;
    let mut widget = super::super::frame::device(app, device, View::Track);
    let controls = crate::control_focus::test_registry::rectangles_in(&mut widget, DRAWN);
    let mut renderer = crate::grid::test_renderer();
    let mut tree = Tree::new(&widget);
    let limits = layout::Limits::new(Size::ZERO, DRAWN);
    let node = widget.as_widget_mut().layout(&mut tree, &renderer, &limits);
    let mut texts = Texts(Vec::new());
    widget
        .as_widget_mut()
        .operate(&mut tree, Layout::new(&node), &renderer, &mut texts);
    widget.as_widget().draw(
        &tree,
        &mut renderer,
        &iced::Theme::Dark,
        &renderer::Style::default(),
        Layout::new(&node),
        mouse::Cursor::Unavailable,
        &Rectangle::with_size(DRAWN),
    );
    let size = Size::new(DRAWN.width as u32, DRAWN.height as u32);
    Drawn {
        texts: texts.0,
        controls,
        pixels: renderer.screenshot(size, 1.0, Color::BLACK),
    }
}

impl Drawn {
    /// Each marked entry by its title, the nearest text to the mark's left on its strip, and whether
    /// its mark is lit: inked in the selection's blue, where a dim one is grey.
    fn marks(&self) -> Vec<(&str, bool)> {
        let marks = self.texts.iter().filter(|(text, _)| text == VARIABLE_MARK);
        marks
            .map(|(_, mark)| {
                let titles = self.texts.iter().filter(|(text, at)| {
                    text != VARIABLE_MARK
                        && at.x < mark.x
                        && (at.center_y() - mark.center_y()).abs() < 3.0
                });
                let title = titles.max_by(|(_, a), (_, b)| a.x.total_cmp(&b.x)).unwrap();
                (title.0.as_str(), self.is_blue(*mark))
            })
            .collect()
    }

    fn is_blue(&self, place: Rectangle) -> bool {
        let pixels = self.within(place);
        let strip = LIVE_DARK.device_title_background.into_rgba8();
        assert!(
            pixels.iter().any(|p| p[0].abs_diff(strip[0]) > 15),
            "the mark is drawn"
        );
        pixels.iter().any(|p| p[2] > p[0].saturating_add(20))
    }

    fn within(&self, place: Rectangle) -> Vec<[u8; 4]> {
        let width = DRAWN.width as usize;
        let (left, right) = (place.x as usize, (place.x + place.width).ceil() as usize);
        let rows = place.y as usize..(place.y + place.height).ceil() as usize;
        let pixels = self.pixels.as_chunks::<4>().0;
        rows.flat_map(|y| pixels[y * width + left..y * width + right].iter().copied())
            .collect()
    }

    fn lit(&self) -> Vec<&str> {
        let marks = self.marks().into_iter();
        marks.filter(|(_, lit)| *lit).map(|(t, _)| t).collect()
    }
}

/// The texts drawn on the faces of `app`'s device that name a marked entry.
fn marked(app: &App, id: DeviceId) -> Vec<String> {
    let drawn = draw(app, id);
    let marks = drawn.marks().into_iter();
    marks.map(|(title, _)| title.to_owned()).collect()
}

/// A Surface whose Target Path is `/{var}`, with one parameter, `/level`, of one number that takes no
/// variable.
fn one_parameter() -> (App, DeviceId) {
    let mut app = new_app();
    let track = app.project().tracks[0].id;
    edit(
        &mut app,
        ProjectEdit::AddDevice {
            track,
            kind: NewDevice::Surface,
            at: None,
        },
    );
    let devices = &app.project().track(track).unwrap().devices;
    let id = devices.last().unwrap().id;
    fold(&mut app, id, true);
    act(&mut app, Action::Add(id, true));
    type_in(&mut app, id, SurfaceField::EntryPath, "/level");
    act(&mut app, Action::AddVariable(id));
    (app, id)
}

/// Gives the entry another argument, which takes the variable `var`.
fn link(app: &mut App, id: DeviceId) {
    let entry = surface_keys(app, id)[0].clone();
    let add = DefinitionEdit::AddField {
        entry: entry.clone(),
        value_type: FieldType::Int,
    };
    run_definition(app, id, add).unwrap();
    let (_, view) = surface(app, id).unwrap();
    let field = view.parameters()[0].fields.last().unwrap().key.clone();
    let variable = qtable_engine::edit::FieldVariable::Named("var".into());
    let take = DefinitionEdit::SetFieldVariable {
        entry,
        field,
        variable,
    };
    run_definition(app, id, take).unwrap();
}

#[test]
fn an_argument_that_takes_a_variable_marks_its_entry_and_the_target_path_marks_none() {
    for expanded in [false, true] {
        // The Target Path alone.
        let (mut app, id) = one_parameter();
        fold(&mut app, id, expanded);
        let (_, view) = surface(&app, id).unwrap();
        assert_eq!(view.path().as_str(), "/{var}");
        assert!(marked(&app, id).is_empty(), "the Target Path alone");
        // An argument and the Target Path, which holds the same variable.
        link(&mut app, id);
        assert_eq!(marked(&app, id), ["/level"], "both");
        // The argument alone.
        type_in(&mut app, id, SurfaceField::Path, "/fixed");
        assert_eq!(surface(&app, id).unwrap().1.path().as_str(), "/fixed");
        assert_eq!(marked(&app, id), ["/level"], "an argument");
        // Neither.
        let (_, view) = surface(&app, id).unwrap();
        let parameter = &view.parameters()[0];
        let (entry, field) = (parameter.key.clone(), parameter.fields[1].key.clone());
        let control = FieldControl::NumberBox;
        let own = DefinitionEdit::SetFieldControl {
            entry,
            field,
            control,
        };
        run_definition(&mut app, id, own).unwrap();
        assert!(marked(&app, id).is_empty(), "none");
    }
}

/// An entry's own path holds no variable (refused since 2026-12-10), so an address never marks one.
#[test]
fn an_entrys_own_path_refuses_a_variable_and_so_marks_nothing() {
    for path in ["/{var}/level", "/{var.var}/level", "/{path.var}/level"] {
        let (mut app, id) = one_parameter();
        let entry = surface_keys(&app, id)[0].clone();
        act(&mut app, Action::Select(id, entry));
        type_in(&mut app, id, SurfaceField::EntryPath, path);
        assert_eq!(app.status.severity(), crate::status::Severity::Error);
        let said = app.status.message().unwrap();
        assert!(
            said.contains("a variable goes in the Target Path"),
            "{said}"
        );
        assert!(marked(&app, id).is_empty());
    }
}

const CLIP: [&str; 7] = [
    "Launch Slot",
    "Launch Clip",
    "Stop Clip",
    "Stop Track",
    "Select Slot",
    "Mute Clip",
    "Transpose",
];

fn sorted(mut names: Vec<&str>) -> Vec<&str> {
    names.sort_unstable();
    names
}

fn clip_without_stop_track() -> Vec<&'static str> {
    sorted(CLIP.into_iter().filter(|e| *e != "Stop Track").collect())
}

#[test]
fn selecting_a_variable_lights_the_entries_that_use_it_and_no_other() {
    let (mut app, id) = preset("Clip", true);
    let drawn = draw(&app, id);
    let titles = drawn.marks().into_iter().map(|(title, _)| title).collect();
    assert_eq!(sorted(titles), sorted(CLIP.to_vec()));
    assert!(drawn.lit().is_empty(), "nothing selected");

    let scene = variable(&app, id, "scene");
    act(&mut app, Action::SelectVariable(id, scene));
    assert_eq!(sorted(draw(&app, id).lit()), clip_without_stop_track());
    let track = variable(&app, id, "track");
    act(&mut app, Action::SelectVariable(id, track));
    assert_eq!(sorted(draw(&app, id).lit()), sorted(CLIP.to_vec()));

    let entry = surface_keys(&app, id)[0].clone();
    act(&mut app, Action::Select(id, entry));
    assert!(draw(&app, id).lit().is_empty(), "an entry selected");
}

/// Collapsed, no title selects: a click on the variable's box does, for as long as it has the focus.
#[test]
fn collapsed_the_variable_whose_box_was_clicked_lights_its_entries() {
    let (mut app, id) = preset("Clip", false);
    assert_eq!(draw(&app, id).marks().len(), 7);
    let names: Vec<_> = {
        let (_, surface) = surface(&app, id).unwrap();
        surface.variables().iter().map(|v| v.name.clone()).collect()
    };
    assert_eq!(names, ["track", "scene"]);
    for (index, lit) in [(1, clip_without_stop_track()), (0, sorted(CLIP.to_vec()))] {
        let key = DraftKey::Surface(id, SurfaceField::Variable(index));
        let clicked = Message::ControlFocused(ControlId::field(View::Track, key));
        let _ = crate::update::update(&mut app, clicked);
        assert_eq!(sorted(draw(&app, id).lit()), lit, "{index}");
    }
    app.control_focus.clear();
    assert!(draw(&app, id).lit().is_empty());
}

#[test]
fn a_deactivated_device_keeps_its_marks_and_lights_them() {
    let (mut app, id) = preset("Clip", true);
    crate::detail_switch::capture(&mut app, "device-off");
    let device = app.project().device(id).unwrap().1;
    assert!(!crate::device_chain::shown_on(&app, device));
    let drawn = draw(&app, id);
    assert_eq!((drawn.marks().len(), drawn.lit().len()), (7, 0));
    let scene = variable(&app, id, "scene");
    act(&mut app, Action::SelectVariable(id, scene));
    assert_eq!(sorted(draw(&app, id).lit()), clip_without_stop_track());
}

/// The mark stands whole between a name that is cut short and the Bang, and moves nothing.
#[test]
fn a_long_name_is_cut_short_before_the_mark_and_no_cell_changes_size() {
    let (mut app, id) = preset("Track", true);
    let before = draw(&app, id).controls;
    let long = "Stop every clip on the chosen track at once";
    let key = surface_keys(&app, id)[0].clone();
    let name = |name: &str| DefinitionEdit::SetName {
        key: key.clone(),
        name: name.into(),
    };
    run_definition(&mut app, id, name(long)).unwrap();
    let drawn = draw(&app, id);
    assert!(drawn.controls == before, "every control stays where it was");
    let bang = DraftKey::Surface(id, SurfaceField::Face(false, 0, 0));
    let bang = ControlId::field_action(View::Track, bang, "fire");
    let bang = drawn.controls.iter().find(|(id, _)| *id == bang).unwrap().1;
    let title = drawn.texts.iter().find(|(text, _)| text == long).unwrap().1;
    let on_strip = |at: &Rectangle| (at.center_y() - bang.center_y()).abs() < 3.0;
    let marks = drawn.texts.iter().filter(|(text, _)| text == VARIABLE_MARK);
    let mark = marks
        .map(|(_, at)| *at)
        .find(|at| on_strip(at) && at.x < bang.x && bang.x - at.x < detail::DEVICE_CELL_WIDTH)
        .expect("the mark");
    assert!(mark.width > 5.0, "{mark:?}");
    assert!(mark.x + mark.width <= bang.x, "left of the Bang");
    assert!(
        title.x + title.width <= mark.x,
        "{title:?} runs into {mark:?}"
    );
    // Nothing of the name is drawn in the gap before the mark.
    let gap = Rectangle {
        x: mark.x.floor() - 2.0,
        width: 2.0,
        ..mark
    };
    let strip = LIVE_DARK.device_title_background.into_rgba8();
    let within = drawn.within(gap);
    assert!(
        within.iter().all(|p| p[0].abs_diff(strip[0]) <= 2),
        "{within:?}"
    );
}

fn follows(app: &App, id: DeviceId, automation: &[AutomationValue], entry: &str) -> Vec<String> {
    follow_lines(app.project(), automation, &subject(app, id, entry))
}

fn subject(app: &App, id: DeviceId, entry: &str) -> Subject {
    let (track, view) = surface(app, id).unwrap();
    let key = EntryKey(entry.into());
    let parameter = view.parameters().iter().any(|p| p.key == key);
    Subject::SurfaceEntry(EntryRef::surface(parameter, track.id, id, &key))
}

#[test]
fn the_info_view_says_which_argument_follows_which_variable_and_its_value_now() {
    let (mut app, id) = preset("Clip", true);
    for (name, value) in [("track", 3.0), ("scene", 5.0)] {
        let key = variable(&app, id, name);
        let field = FaceField {
            device: id,
            entry: EntryKey(TARGET_PATH.into()),
            field: qtable_engine::model::FieldKey(key.0),
            parameter: true,
        };
        act(&mut app, Action::Value(field, value, true));
    }
    let both = ["Track follows track, now 3", "Clip follows scene, now 5"];
    assert_eq!(follows(&app, id, &[], "launch"), both);
    assert_eq!(follows(&app, id, &[], "mute"), both);
    assert_eq!(
        follows(&app, id, &[], "stop-track"),
        ["Track follows track, now 3"]
    );
    // What an envelope or a hand gives the variable, not the number stored under it.
    let automation = AutomationValue {
        field: FieldRef {
            parameter: ParameterRef {
                track: app.project().tracks[0].id,
                device: DeviceRef::Chain(id),
                key: ParameterKey(TARGET_PATH.into()),
            },
            field: qtable_engine::model::FieldKey(variable(&app, id, "track").0),
        },
        value: 7.0,
        state: AutomationState::Following,
    };
    assert_eq!(
        follows(&app, id, &[automation], "stop-track"),
        ["Track follows track, now 7"]
    );
    // The panel shows the lines, beside what it said before.
    let mut state = crate::info::State::default();
    state.show(Id::SurfaceEvent, subject(&app, id, "launch"));
    let panel = crate::info::view(
        &state,
        app.project(),
        &[],
        &Default::default(),
        &Default::default(),
    );
    let said = crate::inspector::hit_path::tests::texts(panel, 400.0);
    for line in both.iter().chain(&["track: 0 to 999, 1000 values"]) {
        assert!(said.iter().any(|s| s == line), "{line} in {said:?}");
    }
}

#[test]
fn arguments_that_share_a_variable_share_a_line_and_the_target_path_has_none() {
    let (mut app, id) = one_parameter();
    let entry = surface_keys(&app, id)[0].0.clone();
    assert!(follows(&app, id, &[], &entry).is_empty());
    link(&mut app, id);
    assert_eq!(follows(&app, id, &[], &entry), ["Arg 2 follows var, now 0"]);
    link(&mut app, id);
    assert_eq!(
        follows(&app, id, &[], &entry),
        ["Arg 2 and Arg 3 follow var, now 0"]
    );
}
