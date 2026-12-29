//! Typing at every number box the window shows, through the real widgets, the window's own event
//! filter and the focus checks it makes.
use crate::app::App;
use crate::control_focus::{View, test_registry::NumberBoxes};
use crate::device_chain::typing_tests::Window;
use crate::drafts::{
    ClipField, ControlId, DraftKey, OutputField, ParticlesField, SceneField, SurfaceField,
    TrackField,
};
use crate::map_mode::Cell;
use crate::messages::Message;
use iced::advanced::widget::{Id, Operation, operation::Focusable};
use iced::keyboard::{Key, Modifiers, key::Named};
use iced::{Rectangle, Size};
use qtable_engine::edit::ProjectEdit;
use qtable_engine::engine::{Command, Engine};
use qtable_engine::model::{Control, NewDevice, ParticleParameter, Project, TrackId};

/// Tall enough that no box needs scrolling to.
const SIZE: Size = Size::new(2400.0, 2400.0);

pub(crate) fn load(path: &str) -> App {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let project = qtable_engine::file::load(root.join(path)).unwrap();
    App::new(Engine::new(project).unwrap(), "120.00".into(), None)
}

fn new() -> App {
    let engine = Engine::new(crate::files::new_project()).unwrap();
    App::new(engine, "120.00".into(), None)
}

pub(crate) fn send(app: &mut App, message: Message) {
    let _ = crate::update::update(app, message);
}

fn select_clip(app: &mut App, slot: usize) -> TrackId {
    let track = app.project().tracks[0].id;
    let action = crate::grid::Action::OpenClip(track, slot);
    send(app, Message::Grid(action));
    track
}

fn transport_and_mixer() -> App {
    let mut app = new();
    send(
        &mut app,
        Message::Outputs(crate::messages::OutputMessage::AddOutput),
    );
    let output = app.project().outputs[0].id;
    let select = crate::grid::Action::SelectTrack(output, false);
    send(&mut app, Message::Grid(select));
    app
}

pub(crate) fn output() -> App {
    let mut app = transport_and_mixer();
    let output = app.project().outputs[0].id;
    let owner = crate::selection::ColumnOwner::Track(output);
    let select = crate::grid::Action::SelectColumn(owner, None);
    send(&mut app, Message::Grid(select));
    let mut stage = app
        .project()
        .track(output)
        .unwrap()
        .output_stage()
        .unwrap()
        .clone();
    (stage.budget_on, stage.refresh_on) = (true, true);
    let edit = ProjectEdit::SetOutputStage { output, stage };
    app.engine.execute(Command::Edit(edit)).unwrap();
    app
}

pub(crate) fn hit() -> App {
    let mut app = load("tests/fixtures/hit-arguments.ron");
    let track = select_clip(&mut app, 0);
    let clip = app.project().clip(track, 0).unwrap().clone();
    let key = crate::inspector::event_editor::ClipKey {
        track,
        slot: 0,
        id: clip.id,
        epoch: app.clip_view.editor.epoch,
    };
    app.clip_view.editor.select_hit(&clip, key, Some(0));
    let event = clip.events[0].definition.event().unwrap().clone();
    for (index, range) in [(0, [-5.0, 20.0]), (1, [0.25, 0.75])] {
        use qtable_engine::edit::DefinitionEdit;
        let (device, info) = app
            .project()
            .track(track)
            .and_then(|t| t.event(&app.project().definitions, &event))
            .unwrap();
        let qtable_engine::model::HitValues::OnHit(fields) = info.values else {
            panic!("a hit holds this event's values");
        };
        let edit = DefinitionEdit::SetFieldRange {
            entry: info.key.clone(),
            field: fields[index].key.clone(),
            range: Some(range),
        };
        let edit = ProjectEdit::edit_definition_of(app.project(), device.id, edit).unwrap();
        app.engine.execute(Command::Edit(edit)).unwrap();
    }
    lengthened(app)
}

pub(crate) fn surface_number() -> App {
    let face = crate::device_chain::typing_tests::surface(Control::NumberBox, true);
    face.window.app
}

pub(crate) fn particles() -> App {
    let (mut app, id) = crate::device_chain::typing_tests::device(NewDevice::Particles);
    if !app.project().device(id).unwrap().1.expanded {
        let edit = ProjectEdit::SetDeviceExpanded {
            device: id,
            expanded: true,
        };
        app.engine.execute(Command::Edit(edit)).unwrap();
    }
    app
}

/// An open Remap with a row that nothing names.
pub(crate) fn remap() -> App {
    let (mut app, id) = crate::device_chain::typing_tests::device(NewDevice::Remap);
    let open = ProjectEdit::SetDeviceExpanded {
        device: id,
        expanded: true,
    };
    let row = ProjectEdit::EditRemap {
        device: id,
        edit: qtable_engine::edit::RemapEdit::AddRow(qtable_engine::edit::PickedNumber {
            argument: 1,
            name: String::new(),
            range: Some([0.0, 1.0]),
            came: None,
        }),
    };
    for edit in [open, row] {
        app.engine.execute(Command::Edit(edit)).unwrap();
    }
    app
}

/// A looping clip whose Follow Action has its own time, with an envelope's point selected.
pub(crate) fn point() -> App {
    use crate::inspector::event_editor::{Action, PointTarget};
    use crate::inspector::{Message as Inspector, lane_view::EditorTab};
    let mut app = load("tests/fixtures/lanes.ron");
    let track = select_clip(&mut app, 0);
    let clip = app.project().clip(track, 0).unwrap().clone();
    if !clip.looping {
        send(
            &mut app,
            Message::Inspector(Inspector::ToggleLoop(track, 0)),
        );
    }
    send(
        &mut app,
        Message::Inspector(Inspector::FollowLinked(track, 0, false)),
    );
    let tab = Inspector::ChooseTab(track, 0, EditorTab::Envelopes);
    send(&mut app, Message::Inspector(tab));
    let key = crate::inspector::event_editor::ClipKey {
        track,
        slot: 0,
        id: clip.id,
        epoch: app.clip_view.editor.epoch,
    };
    let target = clip
        .lanes
        .iter()
        .find_map(|lane| lane.envelope())
        .unwrap()
        .target
        .clone();
    let lane = PointTarget {
        key,
        revision: app.project_revision(),
        target,
    };
    let pick = Inspector::Timeline(Action::PickPoint(lane, 1));
    send(&mut app, Message::Inspector(pick));
    lengthened(app)
}

pub(crate) fn path_variable() -> App {
    let mut app = load("../../examples/path-variable.qtable");
    let track = select_clip(&mut app, 0);
    let clip = app.project().clip(track, 0).unwrap().clone();
    let key = crate::inspector::event_editor::ClipKey {
        track,
        slot: 0,
        id: clip.id,
        epoch: app.clip_view.editor.epoch,
    };
    app.clip_view.editor.select_hit(&clip, key, Some(0));
    lengthened(app)
}

pub(crate) fn scene() -> App {
    let mut app = new();
    let id = app.project().scenes[0].id;
    let action = crate::grid::Action::SelectScene(id);
    send(&mut app, Message::Grid(action));
    app
}

pub(crate) fn mapping() -> App {
    let mut app = crate::map_mode::mapped_app();
    let row = app.project().mappings[0].id;
    send(&mut app, Message::Map(crate::map_mode::Action::Toggle));
    let select = crate::map_mode::Action::SelectRow(row);
    send(&mut app, Message::Map(select));
    app
}

/// Room for every marker to move to a bar of its own.
fn lengthened(mut app: App) -> App {
    let track = app.project().tracks[0].id;
    let mut markers = app.project().clip(track, 0).unwrap().region();
    markers.end = qtable_engine::model::BeatTime(16 * 3840);
    markers.loop_end = markers.end;
    let edit = ProjectEdit::SetClipMarkers {
        track,
        slot: 0,
        markers,
    };
    app.engine.execute(Command::Edit(edit)).unwrap();
    app
}

/// Every enabled box: its control, where it lies and the text it shows.
fn boxes(window: &mut Window) -> Vec<(ControlId, Rectangle, String)> {
    let mut boxes = NumberBoxes::<DraftKey>::default();
    window.operate(&mut boxes);
    boxes.found
}

/// What a box shows once the engine has answered: the signature's boxes show the transport's own.
fn shown(window: &mut Window, control: ControlId) -> String {
    comes(window, |app| {
        app.snapshot.time_signature == app.project().time_signature
    });
    let found = boxes(window);
    let of = |(id, _, text): (ControlId, _, String)| (id == control).then_some(text);
    found.into_iter().find_map(of).unwrap_or("gone".into())
}

fn enter(window: &mut Window, control: ControlId, text: &str) -> String {
    window.type_text(text);
    window.key(Key::Named(Named::Enter));
    shown(window, control)
}

/// Command-Z, then the set as it is.
fn undo(window: &mut Window) -> Project {
    window.chord(Key::Character("z".into()), Modifiers::COMMAND);
    window.app.project().clone()
}

fn name(control: ControlId) -> String {
    format!("{:?} {:?}", control.view(), control.field_key().unwrap())
}

/// Empty ground: the grid between its tracks and its outputs, Main's column under its scenes, and
/// the detail view low on the right.
const EMPTY: [(f32, f32); 3] = [(1200.0, 1000.0), (2340.0, 1000.0), (2200.0, 2330.0)];

/// A number typed at each box lands at a press on empty ground, as one undo step.
fn lands_at_a_press_on_empty_ground(scene: fn() -> App, view: View) {
    let mut wrong = vec![];
    for (control, bounds, _) in shown_in(scene, view) {
        for empty in EMPTY {
            let mut window = Window::new(scene()).sized(SIZE);
            window.click(bounds.center());
            let start = window.app.project().clone();
            window.type_text(pair(control)[0]);
            window.click(iced::Point::from(empty));
            let landed = *window.app.project() != start;
            let open =
                window.app.pending_field.is_some() || window.app.device_chain.face.exact.is_some();
            // Command-Z never touches a mapping.
            let undone = matches!(control.field_key(), Some(DraftKey::Mapping(..)))
                || undo(&mut window) == start;
            if (landed, open, undone) != (true, false, true) {
                wrong.push(format!(
                    "{} at {empty:?}: landed {landed}, still open {open}, one step {undone}",
                    name(control)
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// The boxes of a scene in `view`, and the transport's with the mixer's.
fn shown_in(scene: fn() -> App, view: View) -> Vec<(ControlId, Rectangle, String)> {
    let mut all = boxes(&mut Window::new(scene()).sized(SIZE));
    let transport = view == View::Mixer;
    all.retain(|(id, ..)| id.view() == view || (transport && id.view() == View::ControlBar));
    assert!(
        !all.is_empty(),
        "{:?}",
        boxes(&mut Window::new(scene()).sized(SIZE))
    );
    all
}

/// Runs `check` on every box of a scene, each in a window of its own, and lists what is wrong.
fn each(
    scene: fn() -> App,
    view: View,
    check: fn(&mut Window, ControlId, String) -> Option<String>,
) {
    let mut wrong = vec![];
    for (control, bounds, before) in shown_in(scene, view) {
        let mut window = Window::new(scene()).sized(SIZE);
        window.click(bounds.center());
        if let Some(found) = check(&mut window, control, before) {
            wrong.push(format!("{}: {found}", name(control)));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Two numbers each box can hold, as typed: whole ones, or ones between 0 and 1.
fn pair(control: ControlId) -> [&'static str; 2] {
    match control.field_key() {
        Some(DraftKey::Mapping(_, Cell::Min | Cell::Max)) => ["0.4", "0.7"],
        Some(DraftKey::Clip { field, .. }) => match field {
            ClipField::PointValue(_)
            | ClipField::PointCurve
            | ClipField::EventArgument { argument: 1, .. } => ["0.4", "0.7"],
            ClipField::End => ["7", "8"],
            _ => ["2", "3"],
        },
        Some(DraftKey::SignatureDenominator) => ["2", "8"],
        Some(DraftKey::Output(_, OutputField::Budget)) => ["20", "30"],
        _ => ["2", "3"],
    }
}

/// One click, then a number and Return twice: two values, two undo steps.
fn takes_the_next_number(
    window: &mut Window,
    control: ControlId,
    before: String,
) -> Option<String> {
    let [a, b] = pair(control);
    let start = window.app.project().clone();
    let first = enter(window, control, a);
    let between = window.app.project().clone();
    let second = enter(window, control, b);
    let steps = [undo(window) == between, undo(window) == start];
    // Command-Z never touches a mapping, so there its steps say nothing.
    let mapping = matches!(control.field_key(), Some(DraftKey::Mapping(..)));
    (first == before || first == second || (steps != [true, true] && !mapping))
        .then(|| format!("{before} -> {first} -> {second}, one undo step each: {steps:?}"))
}

/// Whether the transport comes to play, or to stop.
fn reaches(window: &mut Window, playing: bool) -> bool {
    comes(window, |app| app.snapshot.playing == playing)
}

/// Whether `there` comes true. The engine's own thread answers a command, on a busy machine after
/// the window has drawn again.
fn comes(window: &mut Window, there: impl Fn(&App) -> bool) -> bool {
    let limit = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while !there(&window.app) {
        if std::time::Instant::now() > limit {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
        send(&mut window.app, Message::Tick);
    }
    true
}

/// After Return: an arrow steps the box and Space plays; after Escape, the next number lands.
fn stays_selected(window: &mut Window, control: ControlId, before: String) -> Option<String> {
    let [a, b] = pair(control);
    let first = enter(window, control, a);
    window.key(Key::Named(Named::ArrowUp));
    let up = shown(window, control);
    window.key(Key::Named(Named::ArrowDown));
    let down = shown(window, control);
    let stepped = up != first && down != up;
    window.key(Key::Named(Named::Space));
    let played = reaches(window, true);
    window.key(Key::Named(Named::Space));
    let stopped = reaches(window, false);
    window.type_text("9");
    window.key(Key::Named(Named::Escape));
    let cancelled = shown(window, control) == down;
    window.key(Key::Named(Named::Space));
    let played_after_escape = reaches(window, true);
    window.key(Key::Named(Named::Space));
    let stopped = stopped && reaches(window, false);
    let last = enter(window, control, b);
    let landed = last != down;
    (!(stepped && played && stopped && cancelled && played_after_escape && landed)).then(|| {
        format!(
            "{before} -> {first}, up {up}, down {down}, played {played}, stopped {stopped}, \
             cancelled {cancelled}, played after Escape {played_after_escape}, then {last}"
        )
    })
}

/// The box that has the keyboard.
fn typing(window: &mut Window) -> Option<ControlId> {
    let mut boxes = NumberBoxes::<DraftKey>::default();
    window.operate(&mut boxes);
    boxes.typing
}

/// Tab from a clicked box to the next one, which then takes numbers as a clicked box does.
fn takes_the_next_number_after_tab(
    window: &mut Window,
    control: ControlId,
    _: String,
) -> Option<String> {
    window.key(Key::Named(Named::Tab));
    // The next field may be a text field, or the last box may have none after it.
    let reached = typing(window).filter(|reached| *reached != control)?;
    if !window.app.control_focus.has(reached) {
        return Some(format!(
            "{} has the keyboard but not the selection",
            name(reached)
        ));
    }
    let before = shown(window, reached);
    let selected = stays_selected(window, reached, before);
    // Last, since undoing an envelope point's move deselects the point.
    let wrong = selected.or_else(|| {
        let now = shown(window, reached);
        takes_the_next_number(window, reached, now)
    });
    wrong.map(|wrong| format!("to {}: {wrong}", name(reached)))
}

/// Tab after a number and Return reaches the field that Tab alone does, not the window's first one. Shift-Tab
/// reaches the one before, and doesn't switch the Detail View.
fn goes_on_from_the_box_after_return(
    window: &mut Window,
    control: ControlId,
    _: String,
) -> Option<String> {
    let at = window.cursor;
    let mut wrong = None;
    for held in [Modifiers::NONE, Modifiers::SHIFT] {
        window.rest();
        window.click(at);
        window.type_text(pair(control)[0]);
        window.chord(Key::Named(Named::Tab), held);
        let plain = keyboard_in(window);
        window.rest();
        window.click(at);
        enter(window, control, pair(control)[1]);
        window.chord(Key::Named(Named::Tab), held);
        let after = keyboard_in(window);
        if plain != after {
            wrong = Some(format!(
                "Tab with {held:?} reaches {plain:?}, after Return {after:?}"
            ));
        }
    }
    wrong
}

/// Text fields too: Return in any field of `scene` and then Tab reaches what Tab alone does.
fn every_field_goes_on_after_return(scene: fn() -> App) {
    struct Fields(Vec<(String, Rectangle)>);
    impl Operation for Fields {
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
            operate(self);
        }
        fn focusable(&mut self, id: Option<&Id>, bounds: Rectangle, _: &mut dyn Focusable) {
            self.0.push((format!("{id:?}"), bounds));
        }
    }
    let mut fields = Fields(vec![]);
    Window::new(scene()).sized(SIZE).operate(&mut fields);
    assert!(fields.0.len() > 3, "{:?}", fields.0);
    let mut wrong = vec![];
    for (id, bounds) in fields.0 {
        let reached = |keys: &[Named], held| {
            let mut window = Window::new(scene()).sized(SIZE);
            window.click(bounds.center());
            assert_eq!(keyboard_in(&mut window).as_ref(), Some(&id));
            for key in keys {
                let held = match key {
                    Named::Tab => held,
                    _ => Modifiers::NONE,
                };
                window.chord(Key::Named(*key), held);
            }
            keyboard_in(&mut window)
        };
        for held in [Modifiers::NONE, Modifiers::SHIFT] {
            let plain = reached(&[Named::Tab], held);
            let after = reached(&[Named::Enter, Named::Tab], held);
            if plain != after {
                wrong.push(format!(
                    "{id}: Tab with {held:?} {plain:?}, after Return {after:?}"
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

mod every_field_after_return {
    #[test]
    fn hit() {
        super::every_field_goes_on_after_return(super::hit);
    }
    #[test]
    fn particles() {
        super::every_field_goes_on_after_return(super::particles);
    }
    #[test]
    fn remap() {
        super::every_field_goes_on_after_return(super::remap);
    }
    #[test]
    fn output() {
        super::every_field_goes_on_after_return(super::output);
    }
    #[test]
    fn scene() {
        super::every_field_goes_on_after_return(super::scene);
    }
}

/// A slider or dial has a field only while a number is typed at it: Tab goes on from the control.
#[test]
fn tab_after_a_number_typed_over_a_slider_does_not_reach_the_tempo() {
    for control in [Control::Slider, Control::Dial] {
        let mut face = crate::device_chain::typing_tests::surface(control, true);
        let at = face.window.bounds(face.control()).center();
        face.window.click(at);
        for then in [&[Named::Tab][..], &[Named::Enter, Named::Tab]] {
            face.window.type_text("3");
            for key in then {
                face.window.key(Key::Named(*key));
            }
            let reached = keyboard_in(&mut face.window);
            assert!(
                reached.as_ref().is_none_or(|id| !id.contains("Tempo")),
                "{control:?} {then:?}: {reached:?}"
            );
            face.window.rest();
            face.window.click(at);
        }
    }
}

/// With a slider or dial selected no field was let go of, so Shift-Tab is still Live's own: it switches views.
#[test]
fn shift_tab_with_a_slider_selected_switches_the_view() {
    for control in [Control::Slider, Control::Dial] {
        let mut face = crate::device_chain::typing_tests::surface(control, true);
        let at = face.window.bounds(face.control()).center();
        face.window.click(at);
        let before = crate::detail_switch::focused(&face.window.app);
        face.window.chord(Key::Named(Named::Tab), Modifiers::SHIFT);
        assert_eq!(
            crate::detail_switch::focused(&face.window.app),
            before.other()
        );
    }
}

/// The id of the field that has the keyboard.
pub(crate) fn keyboard_in(window: &mut Window) -> Option<String> {
    struct Keyboard(Option<String>);
    impl Operation for Keyboard {
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
            operate(self);
        }
        fn focusable(&mut self, id: Option<&Id>, _: Rectangle, state: &mut dyn Focusable) {
            if state.is_focused() {
                self.0 = Some(format!("{id:?}"));
            }
        }
    }
    let mut keyboard = Keyboard(None);
    window.operate(&mut keyboard);
    keyboard.0
}

macro_rules! scenes {
    ($($scene:ident: $view:ident),*) => {
        mod next_number {
            $(#[test] fn $scene() { super::each(super::$scene, super::View::$view, super::takes_the_next_number) })*
        }
        mod selected {
            $(#[test] fn $scene() { super::each(super::$scene, super::View::$view, super::stays_selected) })*
        }
        mod after_tab {
            $(#[test] fn $scene() { super::each(super::$scene, super::View::$view, super::takes_the_next_number_after_tab) })*
        }
        mod tab_after_return {
            $(#[test] fn $scene() { super::each(super::$scene, super::View::$view, super::goes_on_from_the_box_after_return) })*
        }
        mod past_the_range {
            $(#[test] fn $scene() { super::each(super::$scene, super::View::$view, super::takes_the_nearest_end) })*
        }
        mod pressed_away {
            $(#[test] fn $scene() { super::lands_at_a_press_on_empty_ground(super::$scene, super::View::$view) })*
        }
    };
}
scenes!(
    transport_and_mixer: Mixer,
    hit: Clip,
    surface_number: Track,
    particles: Track,
    point: Clip,
    path_variable: Clip,
    scene: Scene,
    mapping: Mappings,
    output: Output
);

/// What a box shows after a number far below its range, then one far above. None where such a
/// number is refused: no range, one whose end another box sets, or an end not worth guessing at.
fn ends(control: ControlId) -> Option<[&'static str; 2]> {
    let percent = Some(["0 %", "100 %"]);
    match control.field_key()? {
        DraftKey::SignatureNumerator => Some(["1", "99"]),
        DraftKey::SignatureDenominator => Some(["1", "16"]),
        DraftKey::Track(_, TrackField::Delay) | DraftKey::Output(_, OutputField::Latency) => {
            Some(["-1000.00", "1000.00"])
        }
        DraftKey::Output(_, OutputField::FrameRate) => Some(["1.00", "60.00"]),
        DraftKey::Output(_, OutputField::Budget) => Some(["10", "10000"]),
        DraftKey::Output(_, OutputField::Refresh) => Some(["0.10", "10.00"]),
        DraftKey::Surface(_, SurfaceField::Face(..)) => Some(["0.00", "10.00"]),
        DraftKey::Particles(_, field) => match field {
            ParticlesField::Parameter(parameter) => match parameter {
                ParticleParameter::Count => Some(["0", "64"]),
                ParticleParameter::ExpandIn | ParticleParameter::ShrinkOut => {
                    Some(["0.00", "10.00"])
                }
                ParticleParameter::Rate => Some(["1.00", "60.00"]),
                ParticleParameter::KeepAlive => Some(["0.00", "60.00"]),
                _ => None,
            },
            ParticlesField::IdOffset => Some(["0", "2147483583"]),
            _ => None,
        },
        DraftKey::Clip { field, .. } => match field {
            ClipField::PercentA | ClipField::PercentB | ClipField::HitChance { .. } => percent,
            // The first argument has a range; the others are bounded by what an Int holds.
            ClipField::EventArgument { argument: 0, .. } => Some(["-5", "20"]),
            ClipField::EventArgument { argument: 1, .. } => Some(["0.25", "0.75"]),
            ClipField::EventArgument { argument: 4, .. } => Some(["-2147483648", "2147483647"]),
            ClipField::PointValue(_) => Some(["0.00", "1.00"]),
            ClipField::PointCurve => Some(["-1.00", "1.00"]),
            ClipField::HitPath { .. } => Some(["0", "3"]),
            _ => None,
        },
        DraftKey::Scene {
            field: SceneField::PercentA | SceneField::PercentB,
            ..
        } => percent,
        DraftKey::Mapping(_, Cell::Min | Cell::Max) => Some(["0.00", "1.00"]),
        DraftKey::Mapping(_, Cell::Sensitivity) => Some(["1%", "1000%"]),
        _ => None,
    }
}

/// Past either end gives that end, typed again there it stays, and the next number still lands.
fn takes_the_nearest_end(window: &mut Window, control: ControlId, _: String) -> Option<String> {
    let [low, high] = ends(control)?;
    let mut typed = vec![];
    for text in ["-9e15", "-9e15", "9e15", "9e15"] {
        typed.push(enter(window, control, text));
    }
    let [a, _] = pair(control);
    let next = enter(window, control, a);
    let error = window.app.drafts.errors.values().next().cloned();
    (typed != [low, low, high, high] || next == high || error.is_some())
        .then(|| format!("{typed:?}, then {next}, {error:?}"))
}

/// A box after one number and Return, with a clip selected so that the arrows have a use elsewhere.
fn after_return() -> (Window, ControlId) {
    let mut window = Window::new(point()).sized(SIZE);
    let is_chance = |id: &ControlId| {
        let key = id.field_key();
        matches!(key, Some(DraftKey::Clip { field, .. }) if field == ClipField::PercentA)
    };
    let found = boxes(&mut window);
    let (control, bounds, _) = found.into_iter().find(|(id, ..)| is_chance(id)).unwrap();
    window.click(bounds.center());
    assert_eq!(enter(&mut window, control, "40"), "40 %");
    (window, control)
}

#[test]
fn a_key_mapped_to_something_else_is_not_the_boxs() {
    use qtable_engine::edit::MappingEdit;
    use qtable_engine::model::{ControlRef, KeyName, KeySource, Source, TransportControl};
    let (mut window, control) = after_return();
    let edit = MappingEdit::Add {
        source: Source::Key(KeySource {
            key: KeyName("7".into()),
        }),
        control: ControlRef::Transport(TransportControl::Play),
        min: 0.0,
        max: 1.0,
    };
    let edit = Command::Edit(ProjectEdit::EditMapping(edit));
    window.app.engine.execute(edit).unwrap();
    window.type_text("7");
    assert!(reaches(&mut window, true));
    assert_eq!(shown(&mut window, control), "40 %");
}

/// A field that has the keyboard keeps its digits and arrows, whatever box is still selected.
#[test]
fn a_name_being_typed_takes_the_digits_a_selected_box_would() {
    let (mut window, control) = after_return();
    window.app.focus = crate::focus::Focus::Grid;
    window.chord(Key::Character("r".into()), Modifiers::COMMAND);
    assert!(window.app.clip_actions.renaming.is_some(), "a clip's name");
    window.app.control_focus.claim(control);
    window.type_text("7");
    window.key(Key::Named(Named::ArrowUp));
    window.key(Key::Named(Named::Enter));
    assert_eq!(shown(&mut window, control), "40 %");
    let track = window.app.project().tracks[0].id;
    let clip = window.app.project().clip(track, 0).unwrap();
    assert!(clip.name.ends_with('7'), "{:?}", clip.name);
}

/// A press at `empty` leaves the box neither taking a key nor looking as if it would.
fn lets_go(mut window: Window, control: ControlId, empty: (f32, f32)) {
    let before = shown(&mut window, control);
    assert!(window.app.control_focus.has(control));
    window.click(iced::Point::from(empty));
    assert_eq!(window.app.control_focus.current(), None);
    window.key(Key::Named(Named::ArrowUp));
    window.type_text("5");
    window.key(Key::Named(Named::Enter));
    assert_eq!(shown(&mut window, control), before);
}

#[test]
fn a_press_on_the_timelines_empty_space_lets_go_of_the_box() {
    let (window, control) = after_return();
    lets_go(window, control, (1200.0, 2250.0));
}

/// The tempo, which stays in the window whatever the grid selects.
#[test]
fn a_press_on_the_grids_empty_space_lets_go_of_the_box() {
    let mut window = Window::new(new()).sized(SIZE);
    let found = boxes(&mut window).into_iter();
    let mut tempo = found.filter(|(id, ..)| id.field_key() == Some(DraftKey::Tempo));
    let (control, bounds, _) = tempo.next().unwrap();
    window.click(bounds.center());
    assert_eq!(enter(&mut window, control, "90"), "90.00");
    lets_go(window, control, (1200.0, 1000.0));
}

/// Escape puts the old tempo back, so that a click elsewhere has nothing to set; with a pane open over the window
/// it closes that, and the next one puts the tempo back.
#[test]
fn escape_on_a_half_typed_tempo_puts_the_old_one_back() {
    use crate::overlay::Overlay;
    for settings in [false, true] {
        let mut window = Window::new(new()).sized(SIZE);
        let found = boxes(&mut window).into_iter();
        let mut tempo = found.filter(|(id, ..)| id.field_key() == Some(DraftKey::Tempo));
        let (control, bounds, before) = tempo.next().unwrap();
        let set = window.app.project().clone();
        window.click(bounds.center());
        window.type_text("9");
        assert_eq!(shown(&mut window, control), "9");
        if settings {
            let tab = crate::settings_pane::Tab::Display;
            window.app.open_overlay(Overlay::Settings(tab));
            window.key(Key::Named(Named::Escape));
            assert_eq!(window.app.overlay, None, "the pane first");
        }
        window.key(Key::Named(Named::Escape));
        assert_eq!(shown(&mut window, control), before, "settings {settings}");
        // The pane's own tab was the selected control while it stood open.
        assert_eq!(window.app.control_focus.has(control), !settings);
        window.click(iced::Point::new(1200.0, 1000.0));
        assert_eq!(shown(&mut window, control), before);
        assert_eq!(*window.app.project(), set, "nothing landed");
    }
}

#[test]
fn a_press_on_another_control_selects_that_one() {
    use crate::control_focus::test_registry::rectangles_in;
    let (mut window, control) = after_return();
    let is_box: Vec<_> = boxes(&mut window).into_iter().map(|(id, ..)| id).collect();
    let all = rectangles_in(&mut crate::view::view(&window.app), SIZE);
    let (other, bounds) = all
        .into_iter()
        .find(|(id, _)| id.view() == View::Mixer && !is_box.contains(id))
        .unwrap();
    window.click(bounds.center());
    assert!(window.app.control_focus.has(other), "{other:?}");
    assert!(!window.app.control_focus.has(control));
}

#[test]
fn an_open_menu_keeps_the_keys_from_the_box() {
    let (mut window, control) = after_return();
    window
        .app
        .open_overlay(crate::overlay::Overlay::SectionsMenu);
    window.key(Key::Named(Named::ArrowUp));
    window.type_text("7");
    assert_eq!(shown(&mut window, control), "40 %");
}

/// A box in a scrolled chain: the press is compared with where the box shows.
#[test]
fn a_press_on_a_scrolled_box_leaves_it_its_keys() {
    use iced::mouse::{Event as Mouse, ScrollDelta};
    let narrow = Size::new(500.0, 900.0);
    let mut window = Window::new(particles()).sized(narrow);
    let off_screen = boxes(&mut window)
        .into_iter()
        .find(|(id, bounds, _)| id.view() == View::Track && bounds.x > narrow.width);
    let (control, bounds, before) = off_screen.expect("a box right of the window");
    let scrolled = bounds.center_x() - 250.0;
    window.cursor = iced::Point::new(250.0, bounds.center_y());
    let delta = ScrollDelta::Pixels {
        x: -scrolled,
        y: 0.0,
    };
    window.event(iced::Event::Mouse(Mouse::WheelScrolled { delta }));
    let at = window.cursor;
    window.click(at);
    window.type_text(pair(control)[0]);
    let start = window.app.project().clone();
    window.rest();
    window.click(at);
    assert!(
        window.app.pending_field.is_some() && *window.app.project() == start,
        "a press inside the box lands nothing"
    );
    let landed = enter(&mut window, control, pair(control)[1]);
    assert_ne!(landed, before);
}

/// A press on a menu, or beside it to close it, is not a press away from the box.
#[test]
fn a_press_that_closes_a_menu_leaves_the_box_its_keys() {
    let (mut window, control) = after_return();
    let found = boxes(&mut window).into_iter();
    let mut of = found.filter(|(id, ..)| *id == control);
    let (_, bounds, _) = of.next().unwrap();
    window.click(bounds.center());
    window
        .app
        .open_overlay(crate::overlay::Overlay::SectionsMenu);
    window.click(iced::Point::from(EMPTY[0]));
    assert!(window.app.overlay.is_none() && window.app.control_focus.has(control));
    assert_eq!(enter(&mut window, control, "70"), "70 %");
}
