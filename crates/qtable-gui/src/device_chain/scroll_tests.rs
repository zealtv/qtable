//! Execute source navigation's returned tasks on a retained, horizontally scrolled chain.
use super::*;
use iced::advanced::{
    Layout, layout,
    widget::{Operation, Tree, operation},
};
use iced::{Rectangle, Size, Vector};
use qtable_engine::{
    engine::Engine,
    model::{Device, DeviceKind, MonitorDevice, Project},
    source::Source,
};

pub(super) const TRACK: TrackId = TrackId(1);
pub(super) const PARTICLES: DeviceId = DeviceId(1);
pub(super) const MONITOR: DeviceId = DeviceId(2);
pub(super) const SIZE: Size = Size::new(700.0, 210.0);
const OFFSET: f32 = 120.0;

pub(super) fn app() -> App {
    let mut track = Track::new(TRACK, "Stream", 0);
    track.devices = vec![
        Device::new(PARTICLES, DeviceKind::Particles(Box::default())),
        Device::new(MONITOR, DeviceKind::Monitor(MonitorDevice::default())),
    ];
    for device in &mut track.devices {
        device.expanded = true;
    }
    let mut app = App::new(
        Engine::new(Project {
            tracks: vec![track],
            ..Project::default()
        })
        .unwrap(),
        "120".into(),
        None,
    );
    let _ = crate::update::update(
        &mut app,
        Message::Grid(crate::grid::Action::SelectTrack(TRACK, false)),
    );
    app
}

pub(super) fn operate(app: &App, tree: &mut Tree, operation: &mut dyn Operation) {
    operate_at(app, tree, operation, SIZE);
}

fn operate_at(app: &App, tree: &mut Tree, operation: &mut dyn Operation, size: Size) {
    let mut element = view(app, app.project().track(TRACK).unwrap(), View::Track);
    tree.diff(&element);
    let renderer = crate::grid::test_renderer();
    let node =
        element
            .as_widget_mut()
            .layout(tree, &renderer, &layout::Limits::new(Size::ZERO, size));
    element
        .as_widget_mut()
        .operate(tree, Layout::new(&node), &renderer, operation);
}

pub(super) fn run_task(app: &mut App, tree: &mut Tree, task: Task<Message>) {
    run_task_at(app, tree, task, SIZE);
}

fn run_task_at(app: &mut App, tree: &mut Tree, task: Task<Message>, size: Size) {
    use iced::futures::{FutureExt, StreamExt};
    let mut pending = vec![task];
    while let Some(task) = pending.pop() {
        let Some(mut stream) = iced_runtime::task::into_stream(task) else {
            continue;
        };
        while let Some(action) = stream
            .next()
            .now_or_never()
            .expect("navigation needs no external I/O")
        {
            match action {
                iced_runtime::Action::Widget(mut operation) => loop {
                    operate_at(app, tree, operation.as_mut(), size);
                    match operation.finish() {
                        operation::Outcome::Chain(next) => operation = next,
                        _ => break,
                    }
                },
                iced_runtime::Action::Output(message) => {
                    pending.push(crate::update::update(app, message))
                }
                other => panic!("unexpected navigation action: {other:?}"),
            }
        }
    }
}

#[derive(Default)]
struct Offset(Option<f32>);
impl Operation for Offset {
    fn traverse(&mut self, children: &mut dyn FnMut(&mut dyn Operation)) {
        children(self);
    }
    fn scrollable(
        &mut self,
        id: Option<&iced::widget::Id>,
        _: Rectangle,
        _: Rectangle,
        translation: Vector,
        _: &mut dyn operation::Scrollable,
    ) {
        if id == Some(&iced::widget::Id::new(SCROLL)) {
            self.0 = Some(translation.x);
        }
    }
}
pub(super) fn offset(app: &App, tree: &mut Tree) -> f32 {
    let mut query = Offset::default();
    operate(app, tree, &mut query);
    query.0.expect("chain scrollable exists")
}
fn scrolled(app: &App) -> Tree {
    let mut tree = Tree::empty();
    operate(
        app,
        &mut tree,
        &mut operation::scrollable::scroll_to::<()>(
            iced::widget::Id::new(SCROLL),
            scrollable::AbsoluteOffset {
                x: Some(OFFSET),
                y: None,
            },
        ),
    );
    assert_eq!(offset(app, &mut tree), OFFSET, "fixture must overflow");
    tree
}

#[test]
fn an_oversized_source_reveals_its_start_in_the_shown_chain() {
    let mut app = app();
    let mut tree = scrolled(&app);
    let task = crate::update::update(
        &mut app,
        Message::Device(Action::RevealSource(Source::generator(
            TRACK, PARTICLES, "update",
        ))),
    );
    run_task(&mut app, &mut tree, task);
    assert_eq!(shown_track(&app), Some(TRACK));
    assert!(app.project().device(MONITOR).unwrap().1.expanded);
    assert_eq!(offset(&app, &mut tree), 0.0);
}

#[test]
fn a_source_from_a_different_view_still_scrolls_to_its_device() {
    let mut app = app();
    let mut tree = scrolled(&app);
    app.selection.inspector_tab = Tab::Clip;
    let task = crate::update::update(
        &mut app,
        Message::Device(Action::RevealSource(Source::generator(
            TRACK, PARTICLES, "update",
        ))),
    );
    run_task(&mut app, &mut tree, task);
    assert_eq!(shown_track(&app), Some(TRACK));
    assert_eq!(offset(&app, &mut tree), 0.0);
}

fn argument() -> qtable_engine::model::ArgumentRef {
    let field = particles_face::reference(
        TRACK,
        PARTICLES,
        qtable_engine::model::ParticleParameter::Rate,
    );
    qtable_engine::model::ArgumentRef {
        device: field.parameter.device,
        parameter: field.parameter.key,
        field: field.field,
    }
}

#[test]
fn an_offscreen_parameter_source_is_revealed_in_the_shown_chain() {
    let mut app = app();
    let mut tree = scrolled(&app);
    let source = particles_face::reference(
        TRACK,
        PARTICLES,
        qtable_engine::model::ParticleParameter::Rate,
    )
    .parameter
    .source();
    let task = crate::update::update(&mut app, Message::Device(Action::RevealSource(source)));
    run_task(&mut app, &mut tree, task);
    assert_eq!(offset(&app, &mut tree), 0.0);
}

#[test]
fn explicit_go_to_device_still_scrolls_inside_the_shown_chain() {
    let mut app = app();
    let mut tree = scrolled(&app);
    go_to_argument(&mut app, TRACK, &argument());
    let task = crate::browser::reveal(&mut app);
    run_task(&mut app, &mut tree, task);
    assert_eq!(offset(&app, &mut tree), 0.0);
}

// Enough room for the expanded source, with content on both sides of it.
const LONG_SIZE: Size = Size::new(1500.0, 210.0);
fn long_app() -> App {
    let mut project = app().project().clone();
    for id in 10..18 {
        let mut device = Device::new(DeviceId(id), DeviceKind::Pulse(Default::default()));
        device.expanded = false;
        project.tracks[0].devices.insert(0, device);
    }
    project.tracks.push(Track::new(TrackId(2), "Other", 0));
    let mut app = App::new(Engine::new(project).unwrap(), "120".into(), None);
    let _ = crate::update::update(
        &mut app,
        Message::Grid(crate::grid::Action::SelectTrack(TRACK, false)),
    );
    app
}
fn long_offset(app: &App, tree: &mut Tree) -> f32 {
    let mut query = Offset::default();
    operate_at(app, tree, &mut query, LONG_SIZE);
    query.0.unwrap()
}
fn long_scroll(app: &App, tree: &mut Tree, x: f32) {
    operate_at(
        app,
        tree,
        &mut operation::scrollable::scroll_to::<()>(
            iced::widget::Id::new(SCROLL),
            scrollable::AbsoluteOffset {
                x: Some(x),
                y: None,
            },
        ),
        LONG_SIZE,
    );
    assert_eq!(long_offset(app, tree), x);
}
fn click_source(app: &mut App, tree: &mut Tree) {
    let task = crate::update::update(
        app,
        Message::Device(Action::RevealSource(Source::generator(
            TRACK, PARTICLES, "update",
        ))),
    );
    run_task_at(app, tree, task, LONG_SIZE);
}
#[test]
fn a_source_click_keeps_a_visible_device_and_minimally_reveals_both_hidden_edges() {
    let mut app = long_app();
    let mut tree = Tree::empty();
    let track = app.project().track(TRACK).unwrap();
    let left: f32 = track
        .devices
        .iter()
        .take_while(|d| d.id != PARTICLES)
        .map(|d| width(d, &app.project().definitions) + detail::CHAIN_GAP)
        .sum();
    let source_width = width(
        app.project().device(PARTICLES).unwrap().1,
        &app.project().definitions,
    );
    let room = LONG_SIZE.width - 2.0 * detail::CHAIN_INSET;
    assert!(source_width < room);
    let visible = left - 100.0;
    assert!(left + source_width <= visible + room);
    long_scroll(&app, &mut tree, visible);
    click_source(&mut app, &mut tree);
    assert_eq!(long_offset(&app, &mut tree), visible);

    long_scroll(&app, &mut tree, left + 100.0);
    click_source(&mut app, &mut tree);
    assert_eq!(long_offset(&app, &mut tree), left);
    assert!(left > 0.0);

    long_scroll(&app, &mut tree, 0.0);
    click_source(&mut app, &mut tree);
    let least_right = left + source_width - room;
    assert!(least_right > 0.0 && least_right < left);
    assert_eq!(long_offset(&app, &mut tree), least_right.round());

    // Another chain still uses the established left alignment, even when this source would fit.
    long_scroll(&app, &mut tree, visible);
    let _ = crate::update::update(
        &mut app,
        Message::Grid(crate::grid::Action::SelectTrack(TrackId(2), false)),
    );
    assert_eq!(shown_track(&app), Some(TrackId(2)));
    click_source(&mut app, &mut tree);
    assert_eq!(long_offset(&app, &mut tree), left);
}
#[test]
fn revealing_measures_the_source_after_expanding_it() {
    let mut app = long_app();
    crate::edit_actions::run_edit(
        &mut app,
        Command::Edit(ProjectEdit::SetDeviceExpanded {
            device: PARTICLES,
            expanded: false,
        }),
    );
    let mut tree = Tree::empty();
    let initial = 384.0;
    long_scroll(&app, &mut tree, initial);
    let track = app.project().track(TRACK).unwrap();
    let left: f32 = track
        .devices
        .iter()
        .take_while(|d| d.id != PARTICLES)
        .map(|d| width(d, &app.project().definitions) + detail::CHAIN_GAP)
        .sum();
    let room = LONG_SIZE.width - 2.0 * detail::CHAIN_INSET;
    assert!(
        left + width(
            app.project().device(PARTICLES).unwrap().1,
            &app.project().definitions,
        ) <= initial + room,
        "folded source must initially fit"
    );
    click_source(&mut app, &mut tree);
    assert!(app.project().device(PARTICLES).unwrap().1.expanded);
    let right = left
        + width(
            app.project().device(PARTICLES).unwrap().1,
            &app.project().definitions,
        );
    assert!(
        right > initial + room,
        "expanded source must need scrolling"
    );
    assert_eq!(long_offset(&app, &mut tree), (right - room).round());
}
