//! A hit's colour under a hand and typed, in the whole window; and what a change of type says of the lane.
use super::*;
use crate::device_chain::typing_tests::Window;
use crate::inspector::event_editor::{self, ClipKey};
use crate::inspector::lane_kind::tests::{glow, glowing_whole, red_orange_blue};
use crate::inspector::lane_model::tests::mixed_project;
use iced::keyboard::{Key, key::Named};
use iced::{Event, Point, mouse};
use qtable_engine::edit::{DefinitionEdit, LaneEdit, ProjectEdit};
use qtable_engine::engine::{Command, Engine};
use qtable_engine::model::{BeatTime, DeviceId, EntryKey, FieldKey, FieldType, OscAddress};

const TRACK: TrackId = TrackId(1);
const PLACE: Place = Place {
    track: TRACK,
    slot: 0,
    event: 0,
    argument: 0,
};

/// A clip with one hit chosen, whose one argument is a colour.
pub(crate) fn hit_with_colour(text: &str) -> App {
    let engine = Engine::new(crate::files::new_project()).unwrap();
    let mut app = App::new(engine, "120".into(), None);
    let track = app.project().tracks[0].id;
    assert_eq!(track, TRACK);
    let length = BeatTime(3840);
    let edit = |app: &mut App, edit| {
        crate::edit_actions::run_edit(app, Command::Edit(edit));
    };
    let slot = 0;
    let create = ProjectEdit::CreateClip {
        track,
        slot,
        length,
    };
    edit(&mut app, create);
    app.selection.clip = Some(crate::grid::Selection { track, slot });
    app.chrome.detail_open = true;
    app.selection.inspector_tab = crate::inspector_panel::Tab::Clip;
    event_editor::reconcile(&mut app);
    let path = OscAddress::Relative("/flash".into());
    let flash = event_editor::test_event(&mut app, track, path.text()).unwrap();
    let add = LaneEdit::AddEvent(flash.clone());
    edit(
        &mut app,
        ProjectEdit::EditLane {
            track,
            slot,
            edit: add,
        },
    );
    event_editor::sign_lane(&mut app, track, slot, 0, &[FieldType::Colour]);
    let key = ClipKey {
        track,
        slot,
        id: app.project().clip(track, slot).unwrap().id,
        epoch: app.clip_view.editor.epoch,
    };
    let add = event_editor::Action::Add(key, BeatTime(960), flash.into());
    send(&mut app, Message::Timeline(add));
    send(&mut app, PLACE.set(Rgba::parse(text).unwrap()));
    assert_eq!(app.clip_view.editor.selected.unwrap().1, 0);
    app
}

fn send(app: &mut App, message: Message) {
    let _ = crate::update::update(app, crate::messages::Message::Inspector(message));
}

/// The swatch of that hit.
pub(crate) fn bar() -> ControlId {
    ControlId::field_action(View::Clip, PLACE.draft(), BAR)
}

struct Hand(Window);

fn shown(text: &str) -> Hand {
    Hand(Window::new(hit_with_colour(text)).sized(Size::new(1400.0, 900.0)))
}

impl Hand {
    fn held(&self) -> String {
        PLACE.stored(&self.0.app).unwrap().to_string()
    }

    fn part(&self, name: &'static str, x: f32, y: f32) -> Point {
        let id = ControlId::field_action(View::Clip, PLACE.draft(), name);
        let b = self.0.bounds(id);
        Point::new(b.x + x * b.width, b.y + (1.0 - y) * b.height)
    }

    fn to(&mut self, position: Point) {
        self.0.cursor = position;
        self.0
            .event(Event::Mouse(mouse::Event::CursorMoved { position }));
    }

    fn open(&mut self) {
        self.0.rest();
        let at = self.part(BAR, 0.5, 0.5);
        self.0.click(at);
        assert!(self.popup());
    }

    fn popup(&self) -> bool {
        matches!(self.0.app.overlay, Some(Overlay::HitPicker(_)))
    }

    /// Presses on `name` and carries it by `x` and `y` of its size, without letting go.
    fn hold(&mut self, name: &'static str, [x, y]: [f32; 2]) {
        self.0.rest();
        let ends = [[0.5, 0.5], [0.5 + x, 0.5 + y]].map(|[x, y]| self.part(name, x, y));
        self.to(ends[0]);
        let press = mouse::Event::ButtonPressed(mouse::Button::Left);
        self.0.event(Event::Mouse(press));
        self.to(ends[1]);
    }

    fn let_go(&mut self) {
        let release = mouse::Event::ButtonReleased(mouse::Button::Left);
        self.0.event(Event::Mouse(release));
    }
}

#[test]
fn a_hand_on_the_picker_of_a_hit_is_one_edit_when_it_lets_go() {
    let mut hand = shown("#FF8800");
    hand.open();
    let revision = hand.0.app.project_revision();
    hand.hold(PARTS[1], [-0.5, 0.0]);
    assert_eq!(hand.held(), "#FF8800", "nothing yet");
    let typed = hand.0.app.drafts.values[&PLACE.draft()].clone();
    assert_ne!(typed, "#FF8800", "the field shows it");
    hand.let_go();
    assert_eq!(hand.held(), typed);
    assert_eq!(hand.0.app.project_revision(), revision + 1);
    assert!(!hand.0.app.drafts.values.contains_key(&PLACE.draft()));
    assert!(hand.popup(), "it stays for the next hand");
    hand.0.undo();
    assert_eq!(hand.held(), "#FF8800");
}

#[test]
fn a_press_on_the_picker_of_a_hit_takes_the_colour_there() {
    let mut hand = shown("#FF8800");
    hand.open();
    let revision = hand.0.app.project_revision();
    hand.0.rest();
    let place = hand.part(PARTS[0], 0.5, 0.99);
    hand.0.click(place);
    let held = hand.held();
    let near = |cut: std::ops::Range<usize>, wanted: i32| {
        let byte = i32::from_str_radix(&held[cut], 16).unwrap();
        assert!((byte - wanted).abs() <= 8, "{held}");
    };
    near(1..3, 0);
    near(3..5, 255);
    near(5..7, 255);
    assert_eq!(hand.0.app.project_revision(), revision + 1);
    hand.0.undo();
    assert_eq!(hand.held(), "#FF8800");
}

#[test]
fn black_keeps_the_hue_of_a_hit_while_its_picker_is_open_and_alpha_is_its_own() {
    let mut hand = shown("#FF8800");
    hand.open();
    hand.hold(PARTS[1], [-1.2, 0.0]);
    hand.let_go();
    assert_eq!(hand.held(), "#000000");
    hand.hold(PARTS[1], [1.2, 0.0]);
    hand.let_go();
    assert_eq!(hand.held(), "#FF8800");
    hand.hold(PARTS[2], [-1.2, 0.0]);
    hand.let_go();
    assert_eq!(hand.held(), "#FF880000");
}

#[test]
fn a_black_hits_picker_stands_out_from_its_popup() {
    use crate::control::{LIVE_DARK, LIVE_LIGHT};
    for theme in [LIVE_DARK, LIVE_LIGHT] {
        let mut hand = shown("#000000");
        hand.0.app.theme = theme;
        hand.open();
        hand.0.rest();
        for part in &PARTS[..2] {
            let (from, to) = (hand.part(part, 0.0, 1.0), hand.part(part, 1.0, 0.0));
            let size = iced::Size::new(to.x - from.x, to.y - from.y);
            let bounds = iced::Rectangle::new(from, size);
            let edge = hand.0.edge_contrast(bounds, 0.3);
            assert!(edge >= 3.0, "{part}: {edge}");
        }
    }
}

#[test]
fn a_picker_closed_under_a_hand_leaves_the_hit_as_it_is() {
    let mut hand = shown("#FF8800");
    hand.open();
    hand.hold(PARTS[0], [0.3, -0.3]);
    hand.0.key(Key::Named(Named::Escape));
    assert!(!hand.popup());
    hand.let_go();
    assert_eq!(hand.held(), "#FF8800");
    assert!(!hand.0.app.drafts.values.contains_key(&PLACE.draft()));
    // And one whose hit goes, goes.
    hand.open();
    let remove = Message::RemoveEvent(TRACK, 0, 0);
    send(&mut hand.0.app, remove);
    assert!(!hand.popup());
}

#[test]
fn a_hits_colour_is_typed_as_hex_with_its_sign_or_without() {
    let mut app = hit_with_colour("#FF8800");
    let mut typed = |text: &str| {
        let kind = crate::inspector::ArgKind::Colour.name().into();
        let set = Message::Argument(TRACK, 0, 0, 0, kind, text.into());
        send(&mut app, set);
        let error = app.drafts.errors.get(&PLACE.draft()).cloned();
        (PLACE.stored(&app).unwrap().to_string(), error)
    };
    assert_eq!(typed("0088ff"), ("#0088FF".into(), None));
    assert_eq!(typed(" #0088ff40 "), ("#0088FF40".into(), None));
    let (held, error) = typed("#12345");
    assert_eq!(held, "#0088FF40");
    assert!(error.unwrap().contains("six or eight hex digits"));
}

/// A colour's lane has no numbers for another type, and a number's none for a colour.
#[test]
fn a_type_that_drops_the_lane_says_so() {
    let points = red_orange_blue;
    let retyped = |value_type, to| {
        let project = glowing_whole(mixed_project(), value_type, points());
        let mut app = App::new(Engine::new(project).unwrap(), "120".into(), None);
        let lanes = |app: &App| {
            let clip = app.project().clip(TRACK, 0).unwrap();
            let clip = clip.lanes.iter().filter_map(|lane| lane.envelope());
            clip.filter(|envelope| envelope.target == glow("r")).count()
        };
        assert_eq!(lanes(&app), 1);
        let edit = DefinitionEdit::SetFieldType {
            entry: EntryKey("glow".into()),
            field: FieldKey("r".into()),
            value_type: to,
        };
        let action = crate::device_chain::surface_face::Action::Definition(DeviceId(1), edit);
        let action = crate::device_chain::Action::Surface(action);
        let _ = crate::update::update(&mut app, crate::messages::Message::Device(action));
        (lanes(&app), app.status.message().unwrap_or("").to_owned())
    };
    let (lanes, said) = retyped(FieldType::Colour, FieldType::Float);
    assert_eq!(lanes, 0);
    assert!(said.contains("Removed 1 lane, 0 hits"), "{said}");
    // Its hex text is the same colour.
    let (lanes, said) = retyped(FieldType::Colour, FieldType::String);
    assert_eq!(lanes, 1);
    assert!(!said.contains("Removed"), "{said}");
}
