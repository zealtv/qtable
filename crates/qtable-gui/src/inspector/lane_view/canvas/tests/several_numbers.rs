//! The lane of a control that takes several arguments: every gesture through the canvas into the
//! app, as one undo step, and what it leaves of each number.
use super::*;
use crate::app::App;
use crate::clip_shortcuts::Shortcut;
use crate::inspector::event_editor::{self, shapes};
use crate::inspector::lane_kind::tests::{at, place, placed, ways};
use crate::inspector::lane_view::chooser::entries::entries;
use qtable_engine::engine::{Command, Engine};
use qtable_engine::model::{Shape, Way};

/// Out and back with a jump: every kind of stretch, both rows moving but for the last, where y
/// stays.
pub(super) fn moving() -> Vec<Breakpoint> {
    vec![
        at(0, [20.0, 80.0]),
        at(960, [60.0, 40.0]).smooth(),
        at(1920, [80.0, 20.0]),
        at(1920, [10.0, 50.0]).curved(0.5),
        at(2880, [50.0, 90.0]),
        at(3840, [90.0, 90.0]),
    ]
}

pub(super) struct Hand {
    pub(super) app: App,
    pub(super) state: State,
    target: ArgumentRef,
}

impl Hand {
    pub(super) fn new(points: Vec<Breakpoint>) -> Self {
        Self::on_lane(placed(mixed_project(), points), place("x"))
    }

    /// On the lane of `target` in the first track's first clip.
    pub(super) fn on_lane(project: Project, target: ArgumentRef) -> Self {
        let mut app = App::new(Engine::new(project).unwrap(), "120".into(), None);
        app.selection.clip = Some(crate::grid::Selection {
            track: TrackId(1),
            slot: 0,
        });
        app.chrome.detail_open = true;
        app.selection.inspector_tab = crate::inspector_panel::Tab::Clip;
        event_editor::reconcile(&mut app);
        crate::inspector::lane_view::choose_control(&mut app, TrackId(1), 0, target.clone());
        Self {
            app,
            state: State::default(),
            target,
        }
    }

    pub(super) fn key(&self) -> ClipKey {
        ClipKey {
            track: TrackId(1),
            slot: 0,
            id: self.app.project().clip(TrackId(1), 0).unwrap().id,
            epoch: self.app.clip_view.editor.epoch,
        }
    }

    /// The canvas as the clip editor builds it now.
    pub(super) fn lane(&self) -> OneLane {
        let editor = &self.app.clip_view.editor;
        let mut lane = lane_for(self.app.project(), &self.target);
        lane.key = self.key();
        lane.point = editor.point_for(lane.key);
        lane.context.revision = self.app.project_revision();
        lane.context.content = editor.content.clone();
        lane.context.alt_down = editor.alt_down;
        lane.context.shift_down = editor.shift_down;
        lane.context.command_down = editor.command_down;
        lane.context.draw = editor.draw.on;
        lane.context.tempo = self.app.project().tempo.bpm();
        let pad = event_editor::pad_id(TrackId(1), 0);
        lane.context.pad = self.app.control_focus.has(pad);
        lane
    }

    pub(super) fn row(&self, number: usize) -> Lane {
        self.lane().row_lane(bounds().size(), number)
    }

    /// Where the line of `number` stands at `ticks`.
    pub(super) fn on(&self, number: usize, ticks: u64) -> (f32, f32) {
        let row = self.row(number);
        let value = row.line_at(ticks as f64).unwrap();
        (row.x(BeatTime(ticks)), row.y(value))
    }

    /// The middle of the cap over `ticks`.
    pub(super) fn cap(&self, ticks: u64) -> (f32, f32) {
        let lane = self.lane();
        let top = lane.plot(bounds().size()).top;
        (
            self.row(0).x(BeatTime(ticks)),
            top - paint::CAP.height / 2.0,
        )
    }

    pub(super) fn event(&mut self, event: &canvas::Event, to: (f32, f32)) {
        let lane = self.lane();
        if let Some(action) = send(&lane, &mut self.state, event, Some(to)) {
            event_editor::handle(&mut self.app, action);
        }
    }

    pub(super) fn drag(&mut self, from: (f32, f32), by: (f32, f32)) {
        let to = (from.0 + by.0, from.1 + by.1);
        self.event(&press(), from);
        self.event(&motion(to), to);
        self.event(&release(), to);
    }

    pub(super) fn click(&mut self, at: (f32, f32)) {
        self.event(&press(), at);
        self.event(&release(), at);
    }

    pub(super) fn points(&self) -> Vec<Breakpoint> {
        let clip = self.app.project().clip(TrackId(1), 0).unwrap();
        let lane = clip.lanes.iter().filter_map(|lane| lane.envelope());
        let mut lane = lane.filter(|envelope| envelope.target == self.target);
        lane.next().map(|e| e.points.clone()).unwrap_or_default()
    }

    /// `number`'s line, tick by tick of a coarse comb.
    pub(super) fn line(&self, number: usize) -> Vec<f64> {
        let row = self.row(number);
        let ticks = (0..=3840).step_by(60).map(f64::from);
        ticks.filter_map(|ticks| row.line_at(ticks)).collect()
    }

    /// `act` is one undo step, which gives back what was there.
    pub(super) fn once(&mut self, act: impl FnOnce(&mut Self)) -> Vec<Breakpoint> {
        let (before, revision) = (self.points(), self.app.project_revision());
        act(self);
        let after = self.points();
        assert_eq!(self.app.project_revision(), revision + 1, "one edit");
        self.app.engine.execute(Command::Undo).unwrap();
        assert_eq!(self.points(), before, "one step back");
        self.app.engine.execute(Command::Redo).unwrap();
        event_editor::reconcile(&mut self.app);
        after
    }
}

/// The furthest any of `now` is from `then`.
fn apart(then: &[f64], now: &[f64]) -> f64 {
    assert_eq!(then.len(), now.len());
    let pairs = then.iter().zip(now);
    pairs.map(|(a, b)| (a - b).abs()).fold(0.0, f64::max)
}

const MOVING: usize = 6;

#[test]
fn a_dot_dragged_up_changes_its_own_rows_number_and_nothing_else() {
    for number in 0..2 {
        let mut hand = Hand::new(moving());
        let from = hand.on(number, 960);
        let after = hand.once(|hand| hand.drag(from, (0.0, -20.0)));
        let mut expected = moving();
        let value = after[1].number(number);
        assert!(value > moving()[1].number(number) + 5.0, "{value}");
        *expected[1].number_mut(number) = value;
        assert_eq!(after, expected);
        assert_eq!(hand.lane().point, Some(1), "and it stays chosen");
    }
}

#[test]
fn a_dot_dragged_sideways_moves_the_whole_point_and_removes_the_ones_it_passes() {
    let mut hand = Hand::new(moving());
    let (from, to) = (hand.on(1, 960), hand.row(0).x(BeatTime(1440)));
    let after = hand.once(|hand| hand.drag(from, (to - from.0, 0.0)));
    let mut expected = moving();
    expected[1].time = BeatTime(1440);
    assert_eq!(after, expected);
    // A point already chosen moves as a selection does, past what stands there: a new hand.
    let mut hand = Hand::new(moving());
    let (from, to) = (hand.on(1, 960), hand.row(0).x(BeatTime(3360)));
    let after = hand.once(|hand| hand.drag(from, (to - from.0, 0.0)));
    let mut expected = moving();
    expected[1].time = BeatTime(3360);
    let moved = expected.remove(1);
    expected.splice(1..4, [moved]);
    assert_eq!(after, expected);
}

#[test]
fn a_cap_takes_its_point_in_time_only_and_a_click_on_it_chooses_and_then_deletes() {
    let mut hand = Hand::new(moving());
    let (from, to) = (hand.cap(960), hand.row(0).x(BeatTime(1200)));
    let after = hand.once(|hand| hand.drag(from, (to - from.0, 40.0)));
    let mut expected = moving();
    expected[1].time = BeatTime(1200);
    assert_eq!(after, expected);

    let mut hand = Hand::new(moving());
    let revision = hand.app.project_revision();
    hand.click(hand.cap(960));
    assert_eq!(hand.lane().point, Some(1));
    assert_eq!(hand.app.project_revision(), revision);
    let cap = hand.cap(960);
    let after = hand.once(|hand| hand.click(cap));
    assert_eq!(after.len(), MOVING - 1);
    assert_eq!(after[1], moving()[2]);
}

#[test]
fn the_stem_between_the_dots_takes_no_press() {
    let mut hand = Hand::new(moving());
    let x = hand.row(0).x(BeatTime(960));
    let gap = (x, hand.lane().plot(bounds().size()).top + 2.0);
    assert_eq!(
        hand.lane()
            .under(bounds().size(), Point::new(gap.0, gap.1))
            .1,
        Hit::Empty
    );
    let revision = hand.app.project_revision();
    hand.drag(gap, (80.0, 0.0));
    assert_eq!(hand.app.project_revision(), revision);
    let content = hand.app.clip_view.editor.content.as_ref().unwrap();
    assert_eq!(content.range.start, BeatTime(960), "it chooses time");
    assert!(!content.range.is_empty());
}

#[test]
fn a_click_on_a_line_adds_a_point_that_keeps_every_rows_shape_and_timing() {
    // How near each stretch stays. A straight one keeps its line. The curve left after a cut comes
    // from the nearest one there is, as in a slider's lane. A smooth stretch takes its shape from
    // the points beside it, so another point there moves it a little.
    let stretches = [
        (0, 480, 2.0),
        (1, 480, 2.0),
        (0, 1440, 2.0),
        (1, 2400, 1.0),
        (0, 3360, 1e-6),
    ];
    for (number, ticks, near) in stretches {
        let mut hand = Hand::new(moving());
        let before = [hand.line(0), hand.line(1)];
        let at = hand.on(number, ticks);
        let after = hand.once(|hand| hand.click(at));
        assert_eq!(after.len(), MOVING + 1, "at {ticks}");
        for (row, before) in before.iter().enumerate() {
            let apart = apart(before, &hand.line(row));
            assert!(apart < near, "row {row} at {ticks}: {apart}");
        }
    }
}

#[test]
fn a_stretch_dragged_in_one_row_leaves_the_other_and_its_pace() {
    let mut hand = Hand::new(moving());
    let on = hand.on(1, 2400);
    let from = (on.0, on.1 + 11.0);
    let after = hand.once(|hand| hand.drag(from, (0.0, 15.0)));
    let mut expected = moving();
    let by = after[3].number(1) - 50.0;
    assert!(by < -5.0, "{by}");
    for index in [3, 4] {
        *expected[index].number_mut(1) += by;
    }
    assert_eq!(after, expected);
}

#[test]
fn alt_drag_bends_the_stretch_in_every_row_and_two_alt_clicks_straighten_it() {
    let mut hand = Hand::new(moving());
    hand.app.clip_view.editor.alt_down = true;
    let from = hand.on(0, 480);
    let before = hand.line(1);
    let after = hand.once(|hand| hand.drag(from, (0.0, -20.0)));
    let mut expected = moving();
    expected[0].curve = after[0].curve;
    assert!(after[0].curve < 0.0);
    assert_eq!(after, expected);
    assert!(apart(&before, &hand.line(1)) > 1.0, "y takes the same pace");
    // Where y stays level, x says which way is up.
    let level = hand.on(1, 3360);
    let after = hand.once(|hand| hand.drag(level, (0.0, -20.0)));
    assert!(after[4].curve < 0.0);
    let on = hand.on(1, 480);
    let after = hand.once(|hand| {
        hand.click(on);
        hand.click(on);
    });
    assert_eq!(after[0].curve, 0.0);
}

#[test]
fn a_stroke_in_one_row_leaves_the_other_and_says_what_became_a_corner() {
    let mut hand = Hand::new(moving());
    let before = [hand.line(0), hand.line(1)];
    hand.app.clip_view.editor.draw.on = true;
    let from = hand.on(1, 960);
    let after = hand.once(|hand| hand.drag(from, (90.0, -30.0)));
    assert!(ways(&after).iter().all(|way| *way == Way::Plain));
    let by = [0, 1].map(|row| apart(&before[row], &hand.line(row)));
    // Where one curve can't serve both rows, x may leave its line by 3% of its change, up to 60.
    assert!(by[0] <= 1.8 && by[1] > 20.0, "{by:?} {after:?}");
    let said = hand.app.status.message().unwrap_or_default().to_string();
    assert!(said.contains("1 Smooth point became a corner"), "{said}");
}

#[test]
fn a_shape_goes_in_the_row_last_pressed() {
    let mut hand = Hand::new(moving());
    let x = hand.line(0);
    let empty = (hand.on(1, 2200).0, hand.on(1, 1000).1 + 70.0);
    hand.drag(empty, (120.0, 0.0));
    assert_eq!(hand.app.clip_view.editor.row, 1);
    let (key, revision) = (hand.key(), hand.app.project_revision());
    let (y, before) = (hand.line(1), hand.points());
    let shape = Action::InsertShape(key, revision, Shape::Triangle, shapes::Place::Selection);
    hand.once(|hand| event_editor::handle(&mut hand.app, shape));
    let by = [apart(&x, &hand.line(0)), apart(&y, &hand.line(1))];
    let after = hand.points();
    // One curve can't serve both rows there: x may leave its line by 3% of its change, 40.
    assert!(by[0] <= 1.2 && by[1] > 5.0, "{by:?} {before:?} {after:?}");
}

#[test]
fn a_sliders_points_paste_on_the_row_last_pressed() {
    let mut hand = Hand::new(moving());
    let x = hand.line(0);
    let app = &mut hand.app;
    // Copy Level's three points, then press in y's row and paste.
    crate::inspector::lane_view::choose_control(app, TrackId(1), 0, argument("level", "value"));
    let key = hand.key();
    let level = vec![lanes::Identity::Envelope(argument("level", "value"))];
    let whole = content::Selection::time(key, BeatTime(0)..BeatTime(960), level);
    event_editor::handle(&mut hand.app, Action::Content(whole));
    event_editor::regions::shortcut(&mut hand.app, Shortcut::Copy);
    crate::inspector::lane_view::choose_control(&mut hand.app, TrackId(1), 0, place("x"));
    let empty = (hand.on(1, 480).0, hand.on(1, 480).1 + 60.0);
    hand.click(empty);
    assert_eq!(hand.app.clip_view.editor.row, 1);
    hand.once(|hand| event_editor::regions::shortcut(&mut hand.app, Shortcut::Paste));
    assert!(apart(&x, &hand.line(0)) <= 1.0);
    let row = hand.line(1);
    assert!((row[10] - 0.7).abs() < 0.1, "Level's 0.7: {}", row[10]);
}

#[test]
fn delete_takes_the_whole_point_and_counts_it_once() {
    let mut hand = Hand::new(moving());
    hand.click(hand.on(1, 960));
    let content = hand.app.clip_view.editor.content.as_ref().unwrap();
    assert_eq!(content.count(), 1);
    let after = hand.once(|hand| event_editor::regions::shortcut(&mut hand.app, Shortcut::Delete));
    assert_eq!(after.len(), MOVING - 1);
    assert_eq!(after[1], moving()[2]);
}

#[test]
fn several_points_move_in_time_together_and_in_the_pressed_rows_number() {
    let mut hand = Hand::new(moving());
    let empty = (hand.on(1, 2700).0, hand.on(1, 2700).1 + 60.0);
    hand.drag(empty, (hand.row(0).x(BeatTime(3400)) - empty.0, 0.0));
    let from = hand.on(1, 2880);
    let after = hand.once(|hand| hand.drag(from, (0.0, 20.0)));
    let moved: Vec<_> = after.iter().filter(|p| p.time == BeatTime(2880)).collect();
    assert!(
        moved
            .iter()
            .any(|p| p.number(1) < 85.0 && p.number(0) == 50.0)
    );
}

#[test]
fn the_first_point_makes_the_lane_in_one_edit_and_holds_every_number() {
    let mut hand = Hand::new(vec![]);
    assert!(!hand.lane().laned);
    let row = hand.row(1);
    let held = row.line_at(0.0).unwrap();
    let on = (row.x(BeatTime(960)), row.y(held));
    let after = hand.once(|hand| hand.click(on));
    assert_eq!(after, [at(960, [0.0, held])]);
    assert_eq!(hand.lane().point, Some(0));
}

#[test]
fn the_chooser_lists_the_control_once_and_either_argument_opens_its_lane() {
    let mut hand = Hand::new(moving());
    let listed = entries(hand.app.project(), TrackId(1), 0);
    let named = listed[0]
        .items
        .iter()
        .filter(|i| i.target.parameter.0 == "position");
    let named: Vec<_> = named.map(|i| (i.label.as_str(), i.laned)).collect();
    assert_eq!(named, [("Position", true)]);
    crate::inspector::lane_view::choose_control(&mut hand.app, TrackId(1), 0, place("y"));
    let choice = crate::inspector::lane_view::current(&hand.app, TrackId(1), 0);
    assert_eq!(choice.one_lane(), Some(&place("x")));
}

#[test]
fn each_field_of_a_point_sets_its_own_number_and_the_path_its_way() {
    use crate::drafts::ClipField;
    let mut hand = Hand::new(moving());
    hand.click(hand.on(0, 960));
    let track = TrackId(1);
    let typed = |hand: &mut Hand, field, text: &str| {
        hand.once(|hand| event_editor::commit_text(&mut hand.app, track, 0, field, text));
        // Undo and redo let go of the point; a click takes it again.
        if hand.lane().point.is_none() {
            hand.click(hand.on(0, hand.points()[1].time.ticks()));
        }
    };
    typed(&mut hand, ClipField::PointValue(1), "33");
    typed(&mut hand, ClipField::PointValue(0), "44");
    typed(&mut hand, ClipField::PointCurve, "0.25");
    let mut expected = at(960, [44.0, 33.0]).smooth().curved(0.25);
    assert_eq!(hand.points()[1], expected);
    typed(&mut hand, ClipField::PointPosition, "1.2.3");
    expected.time = BeatTime(1440);
    assert_eq!(hand.points()[1], expected);
    hand.once(|hand| event_editor::choose_way(&mut hand.app, track, 0, Way::Plain));
    assert_eq!(hand.points()[1].way, Way::Plain);
}

#[test]
fn a_low_view_shares_one_row_where_the_nearest_line_takes_the_hand() {
    let hand = Hand::new(moving());
    let lane = hand.lane();
    let size = Size::new(600.0, RULER_HEIGHT + PAD_TOP + PAD_BOTTOM + 50.0);
    assert!(lane.layout(size).shared());
    for number in 0..2 {
        let row = lane.row_lane(size, number);
        let at = Point::new(row.x(BeatTime(300)), row.y(row.line_at(300.0).unwrap()));
        assert_eq!(lane.under(size, at).0, number);
    }
}

impl Hand {
    /// Choose all the time there is, as a drag over empty space in y's row does.
    fn choose_all(&mut self) {
        let lane = vec![lanes::Identity::Envelope(place("x"))];
        let all = content::Selection::time(self.key(), BeatTime(0)..BeatTime(3840), lane);
        event_editor::handle(
            &mut self.app,
            Action::OnRow(1, Box::new(Action::Content(all))),
        );
    }
}

#[test]
fn clear_envelope_takes_the_lane_away_whole() {
    use event_editor::menu::{Clicked, ContentCommand, ContentTarget};
    let mut hand = Hand::new(moving());
    let target = ContentTarget {
        key: hand.key(),
        revision: hand.app.project_revision(),
        lane: lanes::Identity::Envelope(place("x")),
        clicked: Clicked::TimeSelection,
        at: BeatTime(0),
    };
    let clear = Action::ContentCommand(target, ContentCommand::ClearEnvelope);
    let after = hand.once(|hand| event_editor::handle(&mut hand.app, clear));
    assert!(after.is_empty());
    assert!(!hand.lane().laned);
}

#[test]
fn simplify_keeps_a_point_that_either_row_needs() {
    let points = vec![
        at(0, [0.0, 0.0]),
        at(960, [25.0, 25.0]),
        at(1920, [50.0, 90.0]),
        at(3840, [100.0, 0.0]),
    ];
    let mut hand = Hand::new(points.clone());
    hand.choose_all();
    let simplify = Action::Simplify(hand.key(), hand.app.project_revision());
    let revision = hand.app.project_revision();
    event_editor::handle(&mut hand.app, simplify);
    assert_eq!(hand.points(), points, "y turns at every one of them");
    assert_eq!(hand.app.project_revision(), revision);

    let mut straight = points;
    straight[1] = at(960, [25.0, 45.0]);
    let mut hand = Hand::new(straight.clone());
    hand.choose_all();
    let simplify = Action::Simplify(hand.key(), hand.app.project_revision());
    let after = hand.once(|hand| event_editor::handle(&mut hand.app, simplify));
    straight.remove(1);
    assert_eq!(after, straight);
}

#[test]
fn whole_points_paste_whole_and_a_sliders_lane_refuses_them() {
    let mut hand = Hand::new(moving());
    hand.click(hand.on(0, 960));
    event_editor::regions::shortcut(&mut hand.app, Shortcut::Copy);
    hand.click((hand.on(1, 3360).0, hand.on(1, 3360).1 + 60.0));
    let after = hand.once(|hand| event_editor::regions::shortcut(&mut hand.app, Shortcut::Paste));
    let pasted = after.iter().filter(|p| p.numbers().eq([60.0, 40.0]));
    assert_eq!(pasted.count(), 2);
    assert_eq!(
        ways(&after)
            .iter()
            .filter(|way| **way == Way::Smooth)
            .count(),
        2
    );

    let (app, level) = (&mut hand.app, argument("level", "value"));
    crate::inspector::lane_view::choose_control(app, TrackId(1), 0, level.clone());
    let lane = vec![lanes::Identity::Envelope(level)];
    let start = content::Selection::time(hand.key(), BeatTime(0)..BeatTime(0), lane);
    event_editor::handle(&mut hand.app, Action::Content(start));
    let revision = hand.app.project_revision();
    event_editor::regions::shortcut(&mut hand.app, Shortcut::Paste);
    assert_eq!(hand.app.project_revision(), revision);
    let said = hand.app.status.message().unwrap_or_default().to_string();
    let refused = "A Place point can't be pasted on a slider's lane";
    assert!(said.ends_with(refused), "{said}");
}
