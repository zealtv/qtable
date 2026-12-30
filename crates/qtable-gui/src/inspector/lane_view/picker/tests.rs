//! The picker beside a colour's lane, and the popup of a low one, under a hand in the whole window.
use super::*;
use crate::device_chain::typing_tests::Window;
use crate::inspector::lane_kind::tests::{glow, glowing, lit, red_orange_blue};
use crate::inspector::lane_model::tests::mixed_project;
use iced::keyboard::{Key, key::Named};
use iced::{Event, Point, mouse};
use qtable_engine::engine::{Command, Engine};
use qtable_engine::model::{ColourModel, Way};

const TALL: Size = Size::new(1400.0, 900.0);
/// Too low for the picker beside the lane.
const LOW: Size = Size::new(1180.0, 350.0);
/// The blue point that fades to white.
const BLUE: usize = 4;
/// Where a drag on the field ends that takes a colour to 90 and 0.5, wherever it was pressed.
const TO_GREEN: [f32; 2] = [90.0 / 360.0, 0.5];

struct Hand {
    window: Window,
}

fn shown(size: Size, count: usize, chosen: &[usize]) -> Hand {
    let project = glowing(
        mixed_project(),
        (ColourModel::Rgb, count),
        red_orange_blue(),
    );
    let mut app = App::new(Engine::new(project).unwrap(), "120".into(), None);
    app.selection.clip = Some(crate::grid::Selection {
        track: TrackId(1),
        slot: 0,
    });
    app.chrome.detail_open = true;
    app.selection.inspector_tab = crate::inspector_panel::Tab::Clip;
    event_editor::reconcile(&mut app);
    app.dividers.capture_lanes();
    super::super::choose_control(&mut app, TrackId(1), 0, glow("r"));
    let mut hand = Hand {
        window: Window::new(app).sized(size),
    };
    hand.choose(chosen);
    hand
}

impl Hand {
    fn app(&self) -> &App {
        &self.window.app
    }

    fn target(&self) -> PointTarget {
        let app = self.app();
        PointTarget {
            key: ClipKey {
                track: TrackId(1),
                slot: 0,
                id: app.project().clip(TrackId(1), 0).unwrap().id,
                epoch: app.clip_view.editor.epoch,
            },
            revision: app.project_revision(),
            target: glow("r"),
        }
    }

    fn choose(&mut self, points: &[usize]) {
        for (at, index) in points.iter().enumerate() {
            let target = self.target();
            self.window.app.clip_view.editor.shift_down = at > 0;
            event_editor::handle(&mut self.window.app, Action::PickPoint(target, *index));
        }
        self.window.app.clip_view.editor.shift_down = false;
    }

    fn points(&self) -> Vec<Breakpoint> {
        let target = self.target();
        event_editor::points_of(self.app(), target.key, &target.target)
            .unwrap()
            .to_vec()
    }

    fn control(&self, name: &'static str) -> ControlId {
        ControlId::action(View::Clip, name, ControlOwner::ClipSlot(TrackId(1), 0))
    }

    /// The point `x`, `y` of the way over the part `name`, y up.
    fn on(&self, name: &'static str, [x, y]: [f32; 2]) -> Point {
        let b = self.window.bounds(self.control(name));
        Point::new(b.x + x * b.width, b.y + (1.0 - y) * b.height)
    }

    fn event(&mut self, event: mouse::Event) {
        self.window.event(Event::Mouse(event));
    }

    fn to(&mut self, position: Point) {
        self.window.cursor = position;
        self.event(mouse::Event::CursorMoved { position });
    }

    /// Presses at `from` and carries it to `to`, without letting go.
    fn hold(&mut self, from: Point, to: Point) {
        self.window.rest();
        self.to(from);
        self.event(mouse::Event::ButtonPressed(mouse::Button::Left));
        self.to(to);
    }

    fn let_go(&mut self) {
        self.event(mouse::Event::ButtonReleased(mouse::Button::Left));
    }

    /// Drags a strip's handle, which stands at its right end, by `by` of its length.
    fn slide(&mut self, name: &'static str, by: f32) {
        let ends = [[0.99, 0.5], [0.99 + by, 0.5]].map(|at| self.on(name, at));
        self.hold(ends[0], ends[1]);
        self.let_go();
    }

    fn click(&mut self, at: Point) {
        self.window.rest();
        self.window.click(at);
    }

    fn chip(&self, name: &'static str, place: usize) -> Point {
        let bounds = self.window.bounds(self.control(name));
        crate::control::colour::chips(bounds)[place].center()
    }

    fn popup(&self) -> bool {
        matches!(self.app().overlay, Some(Overlay::LanePicker(_)))
    }

    /// `act` is one undo step, which gives back what was there.
    fn once(&mut self, act: impl FnOnce(&mut Self)) -> Vec<Breakpoint> {
        let (before, revision) = (self.points(), self.app().project_revision());
        act(self);
        let after = self.points();
        assert_eq!(self.app().project_revision(), revision + 1, "one edit");
        let engine = &mut self.window.app.engine;
        engine.execute(Command::Undo).unwrap();
        assert_eq!(self.points(), before, "one step back");
        self.window.app.engine.execute(Command::Redo).unwrap();
        after
    }
}

/// `points` with the numbers of the one at `index` set to `to`.
fn with(index: usize, to: impl FnOnce(&mut Breakpoint)) -> Vec<Breakpoint> {
    let mut points = red_orange_blue();
    to(&mut points[index]);
    points
}

fn near(found: &[Breakpoint], expected: &[Breakpoint]) {
    assert_eq!(found.len(), expected.len());
    for (found, expected) in found.iter().zip(expected) {
        assert_eq!((found.time, found.way), (expected.time, expected.way));
        let pairs = found.numbers().zip(expected.numbers()).enumerate();
        for (number, (a, b)) in pairs {
            // A pixel of the field.
            let by = if number == 0 { 2.0 } else { 0.01 };
            assert!((a - b).abs() < by, "{number}: {found:?} {expected:?}");
        }
    }
}

#[test]
fn a_hand_on_the_field_shows_on_the_strip_and_is_one_edit_when_it_lets_go() {
    let mut hand = shown(TALL, 3, &[BLUE]);
    let expected = with(BLUE, |point| {
        *point.number_mut(0) = 90.0;
        *point.number_mut(1) = 0.5;
    });
    let after = hand.once(|hand| {
        let [from, to] = [[0.9, 0.7], TO_GREEN].map(|at| hand.on("lane-colour", at));
        hand.hold(from, to);
        assert_eq!(hand.points(), red_orange_blue(), "nothing yet");
        let target = hand.target();
        near(
            hand.app().clip_view.editor.picked(&target).unwrap(),
            &expected,
        );
        hand.let_go();
        assert!(hand.app().clip_view.editor.picking.is_none());
    });
    near(&after, &expected);
}

#[test]
fn a_press_alone_takes_the_chosen_point_to_the_colour_there() {
    let mut hand = shown(TALL, 3, &[BLUE]);
    let expected = with(BLUE, |point| {
        *point.number_mut(0) = 90.0;
        *point.number_mut(1) = 0.5;
    });
    let after = hand.once(|hand| hand.click(hand.on("lane-colour", TO_GREEN)));
    near(&after, &expected);
}

#[test]
fn brightness_and_alpha_are_their_own_strips_and_alpha_has_one_only_where_it_is_sent() {
    let mut hand = shown(TALL, 4, &[BLUE]);
    for (name, number) in [("lane-brightness", 2), ("lane-alpha", 3)] {
        let after = hand.once(|hand| hand.slide(name, -0.5));
        assert!((after[BLUE].number(number) - 0.5).abs() < 0.02, "{after:?}");
        assert_eq!(after[BLUE].number(0), 235.0);
        hand.choose(&[BLUE]);
    }
    let hand = shown(TALL, 3, &[BLUE]);
    let alpha = |hand: &Hand| {
        let picker = of(hand.app(), &hand.target()).unwrap();
        picker.strips().any(|part| part == Part::Alpha)
    };
    assert!(!alpha(&hand));
    assert!(alpha(&shown(TALL, 4, &[BLUE])));
}

#[test]
fn of_several_points_each_takes_the_numbers_that_changed_and_keeps_its_others() {
    let mut hand = shown(TALL, 3, &[1, BLUE]);
    let after = hand.once(|hand| hand.slide("lane-brightness", -0.75));
    for index in [1, BLUE] {
        assert!((after[index].number(2) - 0.25).abs() < 0.02, "{after:?}");
        let before = &red_orange_blue()[index];
        assert_eq!(after[index].number(0), before.number(0));
        assert_eq!(after[index].number(1), before.number(1));
        assert_eq!(after[index].time, before.time);
    }
    let others = |points: &[Breakpoint]| [0, 2, 3, 5].map(|at| points[at].clone());
    assert_eq!(others(&after), others(&red_orange_blue()));
}

#[test]
fn a_chip_sets_the_point_at_once_and_an_empty_one_nothing() {
    let mut hand = shown(TALL, 3, &[BLUE]);
    let green = lit(2880, [120.0, 1.0, 1.0, 1.0], Way::Plain);
    let after = hand.once(|hand| hand.click(hand.chip("lane-chips", 1)));
    assert_eq!(after, with(BLUE, |point| *point = green));
    hand.choose(&[BLUE]);
    let revision = hand.app().project_revision();
    hand.click(hand.chip("lane-chips", 3));
    assert_eq!(hand.app().project_revision(), revision);
    assert_eq!(hand.app().clip_view.editor.chip, 1, "the one taken last");
}

#[test]
fn with_no_point_chosen_it_shows_the_colour_now_and_takes_no_hand() {
    let mut hand = shown(TALL, 3, &[]);
    let revision = hand.app().project_revision();
    hand.slide("lane-colour", -0.5);
    hand.slide("lane-brightness", -0.5);
    hand.click(hand.chip("lane-chips", 1));
    assert_eq!(hand.app().project_revision(), revision);
    assert!(hand.app().clip_view.editor.picking.is_none());

    let picker = Picker {
        held: vec![90.0, 0.5, 0.75, 1.0],
        ..of(hand.app(), &hand.target()).unwrap()
    };
    assert_eq!(picker.colour().numbers(), [90.0, 0.5, 0.75, 1.0]);
}

#[test]
fn the_arrow_keys_move_the_colour_of_the_chosen_point() {
    let mut hand = shown(TALL, 3, &[BLUE]);
    hand.click(hand.on("lane-colour", [0.5, 0.5]));
    hand.choose(&[BLUE]);
    let before = hand.points()[BLUE].number(0);
    hand.window.key(Key::Named(Named::ArrowRight));
    let after = hand.points()[BLUE].number(0);
    assert!(after > before && after < before + 10.0, "{before} {after}");
}

#[test]
fn a_low_lanes_bar_opens_the_picker_which_goes_with_its_point() {
    let mut hand = shown(LOW, 3, &[BLUE]);
    hand.click(hand.on(BAR, [0.5, 0.5]));
    assert!(hand.popup(), "the bar opens it");
    let after = hand.once(|hand| {
        let [from, to] = [[0.9, 0.7], TO_GREEN].map(|at| hand.on("lane-popup-colour", at));
        hand.hold(from, to);
        hand.let_go();
    });
    assert!((after[BLUE].number(0) - 90.0).abs() < 3.0, "{after:?}");

    let mut hand = shown(LOW, 3, &[BLUE]);
    hand.click(hand.on(BAR, [0.5, 0.5]));
    hand.click(hand.chip("lane-popup-chips", 0));
    assert_eq!(hand.points()[BLUE].number(0), 0.0);
    assert!(hand.popup(), "it stays for another try");
    hand.window.key(Key::Named(Named::Escape));
    assert!(!hand.popup());
    let bar = hand.control(BAR);
    assert_eq!(hand.app().control_focus.current(), Some(bar));

    let mut hand = shown(LOW, 3, &[]);
    hand.click(hand.on(BAR, [0.5, 0.5]));
    assert!(!hand.popup(), "there is no point to set");
}

#[test]
fn the_popups_empty_chips_stand_out_from_its_ground() {
    use crate::control::{LIVE_DARK, LIVE_LIGHT};
    for theme in [LIVE_DARK, LIVE_LIGHT] {
        let mut hand = shown(LOW, 3, &[BLUE]);
        hand.window.app.theme = theme;
        hand.click(hand.on(BAR, [0.5, 0.5]));
        hand.window.rest();
        let bounds = hand.window.bounds(hand.control("lane-popup-chips"));
        let last = *crate::control::colour::chips(bounds).last().unwrap();
        let edge = hand.window.edge_contrast(last, 0.5);
        assert!(edge >= 3.0, "{edge}");
    }
}

#[test]
fn a_hand_that_never_let_go_leaves_no_colour_behind() {
    let mut hand = shown(TALL, 3, &[BLUE]);
    let [from, to] = [[0.9, 0.7], TO_GREEN].map(|at| hand.on("lane-colour", at));
    hand.hold(from, to);
    assert!(hand.app().clip_view.editor.picking.is_some());
    let tab = Message::ChooseTab(TrackId(1), 0, super::super::EditorTab::Overview);
    let _ = crate::update::update(
        &mut hand.window.app,
        crate::messages::Message::Inspector(tab),
    );
    assert!(hand.app().clip_view.editor.picking.is_none());
    assert_eq!(hand.points(), red_orange_blue());
}

/// Selects the time `range` of the lane, both its ends inside.
fn select(hand: &mut Hand, range: Range<u64>) {
    let target = hand.target();
    let lane = event_editor::lanes::Identity::Envelope(target.target);
    let range = BeatTime(range.start)..BeatTime(range.end);
    let selection = event_editor::content::Selection::time(target.key, range, vec![lane]);
    event_editor::handle(&mut hand.window.app, Action::Content(selection));
}

/// `red_orange_blue` with hue 120 on the points from 1 to `BLUE`, and those that fade to them and from
/// them as they were.
fn split_to_green() -> Vec<Breakpoint> {
    let old = red_orange_blue();
    let mut green = old[1..=BLUE].to_vec();
    for point in &mut green {
        *point.number_mut(0) = 120.0;
    }
    [&old[..2], &green, &old[BLUE..]].concat()
}

/// What is outside keeps its fades, as under a drag (decided 2026-12-30).
#[test]
fn a_colour_for_a_time_selection_splits_the_points_alone_on_its_ends() {
    let mut hand = shown(TALL, 3, &[]);
    select(&mut hand, 1440..2880);
    let after = hand.once(|hand| hand.click(hand.chip("lane-chips", 1)));
    assert_eq!(after, split_to_green());
    // The two there now are split already, and the same colour splits nothing.
    hand.click(hand.chip("lane-chips", 2));
    assert_eq!(hand.points().len(), after.len());
    let revision = hand.app().project_revision();
    hand.click(hand.chip("lane-chips", 2));
    assert_eq!(hand.app().project_revision(), revision);
    // Nothing fades to the start of the clip, and a point within is not on an end.
    let mut hand = shown(TALL, 3, &[]);
    select(&mut hand, 0..1500);
    let after = hand.once(|hand| hand.click(hand.chip("lane-chips", 1)));
    assert_eq!(after.len(), red_orange_blue().len());
    // Where no point stands on either end, none is added.
    let mut hand = shown(TALL, 3, &[]);
    select(&mut hand, 1500..2700);
    let after = hand.once(|hand| hand.click(hand.chip("lane-chips", 1)));
    let times = |points: &[Breakpoint]| points.iter().map(|p| p.time).collect::<Vec<_>>();
    assert_ne!(after, red_orange_blue());
    assert_eq!(times(&after), times(&red_orange_blue()));
}

#[test]
fn a_hand_on_the_picker_shows_the_split_that_it_makes_when_it_lets_go() {
    let mut hand = shown(TALL, 3, &[]);
    select(&mut hand, 1440..2880);
    let after = hand.once(|hand| {
        let [from, to] = [[0.9, 0.7], TO_GREEN].map(|at| hand.on("lane-colour", at));
        hand.hold(from, to);
        let target = hand.target();
        let picked = hand.app().clip_view.editor.picked(&target).unwrap();
        assert_eq!(picked.len(), red_orange_blue().len() + 2);
        let picked = picked.to_vec();
        // The picker and the rings go with the points inside.
        let picker = of(hand.app(), &target).unwrap();
        assert_eq!(picker.chosen, [2, 3, 4, 5]);
        assert!((picker.colour().hue - 90.0).abs() < 2.0);
        let content = hand.app().clip_view.editor.shown_content().unwrap();
        let ringed: Vec<_> = content.points.iter().map(|(_, index)| *index).collect();
        assert_eq!(ringed, picker.chosen);
        hand.let_go();
        assert_eq!(hand.points(), picked);
    });
    let old = red_orange_blue();
    assert_eq!(
        [&after[..2], &after[6..]].concat(),
        [&old[..2], &old[4..]].concat()
    );
}
