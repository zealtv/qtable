//! Map Mode's blue in the whole window, with more scenes and tracks than fit: it lies on what shows, and
//! a press picks what is seen there.
use super::view::{
    CLIP_COLUMNS, FOOTER_COLUMNS, HEADER_COLUMNS, OUTPUT_COLUMNS, OUTPUT_FOOTER_COLUMNS,
    OUTPUT_HEADER_COLUMNS, SCENE_ROWS,
};
use super::*;
use crate::app::App;
use crate::control::map_layer::collect;
use crate::device_chain::typing_tests::Window;
use crate::map_mode::keys::tests::bind;
use iced::advanced::widget::{Id, Operation, operation::scrollable};
use iced::{Size, Vector};
use qtable_engine::engine::Engine;
use qtable_engine::model::{ControlRef, Project, Scene, SceneId, TrackId};

const SCENES: u64 = 24;

/// A set in Map Mode with more scenes and tracks than the window shows.
pub(crate) fn app() -> App {
    let scene = |id| Scene {
        id: SceneId(id),
        name: String::new(),
        follow_actions: Default::default(),
        tempo: None,
        time_signature: None,
    };
    let output =
        |id: u64| Track::new_output(TrackId(200 + id), format!("Output {id}"), "127.0.0.1", 9000);
    let project = Project {
        tracks: (1..=14)
            .map(|id| Track::new(TrackId(id), format!("T{id}"), SCENES as usize))
            .collect(),
        outputs: (1..=4).map(output).collect(),
        scenes: (1..=SCENES).map(scene).collect(),
        ..Project::default()
    };
    let mut app = App::new(Engine::new(project).unwrap(), "120".into(), None);
    app.map_mode.on = true;
    app
}

/// The room of the scrollable `id`, and how far its content reaches past it.
struct Room {
    id: Id,
    found: Option<(Rectangle, Vector)>,
}

impl Operation for Room {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }
    fn scrollable(
        &mut self,
        id: Option<&Id>,
        bounds: Rectangle,
        content: Rectangle,
        _: Vector,
        _: &mut dyn iced::advanced::widget::operation::Scrollable,
    ) {
        if id == Some(&self.id) {
            let past = Vector::new(content.width - bounds.width, content.height - bounds.height);
            self.found = Some((bounds, past));
        }
    }
}

fn room(window: &mut Window, id: &'static str) -> (Rectangle, Vector) {
    let id = Id::new(id);
    let mut room = Room { id, found: None };
    window.operate(&mut room);
    room.found.expect("the scrollable is there")
}

/// Scrolls the rows and the columns to a part of the way, 0 to 1.
fn scroll(window: &mut Window, down: f32, across: f32) {
    let rows = [(SCENE_ROWS, down)];
    let columns = [
        CLIP_COLUMNS,
        HEADER_COLUMNS,
        FOOTER_COLUMNS,
        OUTPUT_COLUMNS,
        OUTPUT_HEADER_COLUMNS,
        OUTPUT_FOOTER_COLUMNS,
    ];
    for (id, part) in rows.into_iter().chain(columns.map(|id| (id, across))) {
        let (_, past) = room(window, id);
        let to = scrollable::AbsoluteOffset {
            x: Some((past.x * part).round()),
            y: Some((past.y * part).round()),
        };
        window.operate(&mut scrollable::scroll_to::<()>(Id::new(id), to));
    }
}

fn regions(window: &mut Window) -> Vec<(Rectangle, ControlRef)> {
    collect(|operation| window.operate(operation))
}

/// The room of the scenes' rows, under the header that stays above them.
fn rows(window: &mut Window) -> Rectangle {
    let (room, past) = room(window, SCENE_ROWS);
    assert!(past.y > 0.0, "more scenes than fit");
    Rectangle {
        y: room.y + HEADER_H,
        height: room.height - HEADER_H,
        ..room
    }
}

/// The window at 100 and at 150 %, which leaves it two thirds of the points.
const ZOOMS: [f32; 2] = [1.0, 1.5];

fn window(zoom: f32) -> Window {
    Window::new(app()).sized(Size::new(1400.0, 900.0) * (1.0 / zoom))
}

#[test]
fn the_blue_of_what_scrolls_stays_in_its_room_and_over_nothing_else() {
    for zoom in ZOOMS {
        let mut window = window(zoom);
        for (down, across) in [
            (0.0, 0.0),
            (0.0, 0.47),
            (0.47, 0.0),
            (0.47, 0.47),
            (1.0, 1.0),
        ] {
            scroll(&mut window, down, across);
            let rows = rows(&mut window);
            let found = regions(&mut window);
            let at = format!("{:?}, {down} down, {across} across", window.size());
            let inside = |area: &Rectangle| {
                area.y >= rows.y - 0.01 && area.y + area.height <= rows.y + rows.height + 0.01
            };
            let mut shown = 0;
            for (area, control) in &found {
                if matches!(control, ControlRef::Scene(_) | ControlRef::ClipSlot { .. }) {
                    assert!(inside(area), "{at}: {control:?} at {area:?}, rows {rows:?}");
                    shown += 1;
                }
            }
            assert!(shown > 10, "{at}");
            for (i, (area, control)) in found.iter().enumerate() {
                for (other, with) in &found[i + 1..] {
                    let both = area.intersection(other);
                    let both = both.filter(|both| both.width > 0.1 && both.height > 0.1);
                    assert_eq!(both, None, "{at}: {control:?} under {with:?}");
                }
            }
        }
    }
}

/// Below the rows and above them, where a hidden scene's button would lie were it not cut.
#[test]
fn a_press_past_the_rows_picks_what_is_seen_there() {
    for zoom in ZOOMS {
        let mut window = window(zoom);
        scroll(&mut window, 0.47, 0.0);
        let rows = rows(&mut window);
        let launch = regions(&mut window)
            .into_iter()
            .find(|(_, control)| matches!(control, ControlRef::Scene(_)))
            .expect("a scene shows")
            .0;
        let x = launch.center_x();
        window.click(Point::new(x, rows.y + rows.height / 2.0));
        let picked = window.app.map_mode.selected_control.take();
        assert!(matches!(picked, Some(ControlRef::Scene(_))), "{picked:?}");
        window.click(Point::new(x, rows.y - HEADER_H / 2.0));
        let picked = window.app.map_mode.selected_control.take();
        assert_eq!(picked, Some(ControlRef::TrackSelect(TrackId(0))), "Main");
        window.click(Point::new(x, rows.y + rows.height + FOOTER_H / 2.0));
        let picked = window.app.map_mode.selected_control.take();
        assert!(
            matches!(picked, Some(ControlRef::Transport(_))),
            "Stop All Clips is there, not {picked:?}"
        );
        // Over the mixer, where little can be mapped, a hidden scene's button has nothing on top of it.
        let mixer = rows.y + rows.height + FOOTER_H + CELL_H;
        for down in [15.0, 30.0, 45.0, 60.0] {
            window.click(Point::new(x, mixer + down));
            let picked = window.app.map_mode.selected_control.take();
            assert!(
                !matches!(picked, Some(ControlRef::Scene(_))),
                "{picked:?}, {down} into the mixer"
            );
        }
    }
}

#[test]
fn a_mapping_on_a_scene_out_of_sight_stays_and_shows_once_scrolled_to() {
    let mut app = app();
    let last = ControlRef::Scene(SceneId(SCENES));
    bind(&mut app, "g", last.clone());
    let mut window = Window::new(app);
    let shows = |window: &mut Window| regions(window).iter().any(|(_, control)| *control == last);
    assert!(!shows(&mut window));
    scroll(&mut window, 1.0, 0.0);
    assert!(shows(&mut window));
    let mappings = &window.app.project().mappings;
    assert_eq!(mappings.len(), 1);
    assert_eq!(mappings[0].control, last);
}
