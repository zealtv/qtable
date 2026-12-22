//! Reordering by dragging a title strip on the expanded face (decided 2026-12-09), driven through
//! the real face in a retained widget tree: the messages its widgets publish go through `update`,
//! and the window subscription's own message for each event follows, as iced delivers them.
use super::*;
use crate::device_chain::surface_face::reorder::{self, Landing};
use crate::style::detail;
use qtable_engine::edit::SurfaceEdit;
use qtable_engine::engine::Command as EngineCommand;

/// One input event: the widgets answer first, then the subscription's message for it arrives.
fn input(interaction: &mut Interaction, app: &mut App, id: DeviceId, event: Event, point: Point) {
    interaction.step(app, id, event.clone(), point);
    let status = if interaction.captured {
        iced::event::Status::Captured
    } else {
        iced::event::Status::Ignored
    };
    if let Some(message) = crate::window_event(event, status) {
        let task = crate::update::update(app, message);
        interaction.task(app, id, task);
    }
}

fn moved(point: Point) -> Event {
    Event::Mouse(mouse::Event::CursorMoved { position: point })
}

/// The Surface of the reorder mockup (accepted 2026-12-09): TILT's events `start`, `stop` and parameters `gain`, `slope`, `angle`,
/// then BG's event `start` and parameter `gain`. Returns the keys by path.
fn grouped() -> (
    App,
    DeviceId,
    std::collections::HashMap<&'static str, EntryKey>,
) {
    let (mut app, id) = app();
    let mut keys = std::collections::HashMap::new();
    for (parameter, path) in [
        (false, "/all/tilt/start"),
        (false, "/all/tilt/stop"),
        (true, "/all/tilt/gain"),
        (true, "/all/tilt/slope"),
        (true, "/all/tilt/angle"),
        (false, "/all/bg/start"),
        (true, "/all/bg/gain"),
    ] {
        act(&mut app, Action::Add(id, parameter));
        let key = selected(&app, id).unwrap();
        definition(
            &mut app,
            id,
            DefinitionEdit::SetEntryPath {
                key: key.clone(),
                path: OscAddress::Absolute(path.into()),
            },
        );
        keys.insert(path, key);
    }
    assert!(app.project().device(id).unwrap().1.expanded);
    (app, id, keys)
}

fn parameters(app: &App, id: DeviceId) -> Vec<String> {
    let (_, t) = surface(app, id).unwrap();
    t.parameters()
        .iter()
        .map(|p| p.path.text().to_owned())
        .collect()
}

fn events(app: &App, id: DeviceId) -> Vec<String> {
    let (_, t) = surface(app, id).unwrap();
    t.events()
        .iter()
        .map(|e| e.path.text().to_owned())
        .collect()
}

fn index_of(app: &App, id: DeviceId, key: &EntryKey) -> (bool, usize) {
    let (_, t) = surface(app, id).unwrap();
    match t.events().iter().position(|e| &e.key == key) {
        Some(at) => (false, at),
        None => (
            true,
            t.parameters().iter().position(|p| &p.key == key).unwrap(),
        ),
    }
}

/// A point on the cell's title strip, in the cell's upper half (a landing before it), found from
/// its first control (a parameter's slider, an event's bang).
fn title(app: &App, id: DeviceId, key: &EntryKey) -> Point {
    let (parameter, index) = index_of(app, id, key);
    if parameter {
        let control = Interaction::bounds(
            app,
            id,
            ControlId::field(
                View::Track,
                DraftKey::Surface(id, SurfaceField::Face(true, index, 0)),
            ),
        );
        Point::new(
            control.x + 10.0,
            control.y - detail::DEVICE_ROW_GAP - detail::DEVICE_CELL_STRIP / 2.0,
        )
    } else {
        // A strip-only cell's strip is the whole cell: keep to its upper half.
        let bang = bang(app, id, index);
        Point::new(bang.x - 30.0, bang.y + 4.0)
    }
}

fn bang(app: &App, id: DeviceId, index: usize) -> Rectangle {
    Interaction::bounds(
        app,
        id,
        ControlId::field_action(
            View::Track,
            DraftKey::Surface(id, SurfaceField::Face(false, index, 0)),
            "fire",
        ),
    )
}

/// A point in the lower half of a parameter's cell: its slider.
fn lower(app: &App, id: DeviceId, key: &EntryKey) -> Point {
    let (_, index) = index_of(app, id, key);
    Interaction::bounds(
        app,
        id,
        ControlId::field(
            View::Track,
            DraftKey::Surface(id, SurfaceField::Face(true, index, 0)),
        ),
    )
    .center()
}

/// Undo steps in the history (undo all, then redo all back).
fn steps(app: &mut App) -> usize {
    let mut count = 0;
    while app.engine.can_undo() {
        app.engine.execute(EngineCommand::Undo).unwrap();
        count += 1;
    }
    for _ in 0..count {
        app.engine.execute(EngineCommand::Redo).unwrap();
    }
    count
}

/// Press at `from`, move through `path`, release at its last point.
fn drag(interaction: &mut Interaction, app: &mut App, id: DeviceId, from: Point, path: &[Point]) {
    input(interaction, app, id, button(true), from);
    for point in path {
        input(interaction, app, id, moved(*point), *point);
    }
    let end = path.last().copied().unwrap_or(from);
    input(interaction, app, id, button(false), end);
}

/// The retained tree's shape: each widget's tag, depth first.
fn shape(tree: &Tree) -> Vec<(usize, iced::advanced::widget::tree::Tag)> {
    fn walk(tree: &Tree, depth: usize, out: &mut Vec<(usize, iced::advanced::widget::tree::Tag)>) {
        out.push((depth, tree.tag));
        for child in &tree.children {
            walk(child, depth + 1, out);
        }
    }
    let mut out = vec![];
    walk(tree, 0, &mut out);
    out
}

#[test]
fn dragging_angle_above_gain_moves_it_there_in_one_undo_step() {
    let (mut app, id, keys) = grouped();
    let (angle, gain) = (&keys["/all/tilt/angle"], &keys["/all/tilt/gain"]);
    let before = parameters(&app, id);
    let setup = steps(&mut app);
    let from = title(&app, id, angle);
    let onto = title(&app, id, gain);
    let mut interaction = Interaction::new();
    input(&mut interaction, &mut app, id, button(true), from);
    // The press selects the entry, as a click on the title always has, and arms the drag.
    assert_eq!(selected(&app, id).as_ref(), Some(angle));
    let held = shape(&interaction.tree);
    // Past the threshold, then over `gain`'s title strip: the upper half lands before it.
    let near = Point::new(from.x, from.y + 6.0);
    input(&mut interaction, &mut app, id, moved(near), near);
    input(&mut interaction, &mut app, id, moved(onto), onto);
    input(&mut interaction, &mut app, id, moved(onto), onto);
    let drag = app.device_chain.entry_drag.as_ref().unwrap();
    assert!(drag.moved);
    assert_eq!(
        drag.over,
        Some(Landing {
            beside: gain.clone(),
            after: false
        })
    );
    // Mid-gesture the face keeps its widget tree: the line and the dimmed cell are drawn, not
    // built, so no widget's state is lost to a rebuild mid-gesture (a risk the reorder design named,
    // 2026-12-09). A stateful widget added or taken
    // away (the title's mouse area, say) changes the shape; a plain container doesn't, since it
    // passes its content's tree through.
    assert!(
        shape(&interaction.tree) == held,
        "the face's widget tree changed mid-drag"
    );
    assert_eq!(
        parameters(&app, id),
        before,
        "nothing moves before the release"
    );
    input(&mut interaction, &mut app, id, button(false), onto);
    assert!(app.device_chain.entry_drag.is_none());
    assert_eq!(
        parameters(&app, id),
        [
            "/all/tilt/angle",
            "/all/tilt/gain",
            "/all/tilt/slope",
            "/all/bg/gain"
        ]
    );
    assert_eq!(selected(&app, id).as_ref(), Some(angle));
    assert_eq!(steps(&mut app), setup + 1);
    assert_eq!(app.engine.undo_label(), Some("Edit Definition"));
    app.engine.execute(EngineCommand::Undo).unwrap();
    assert_eq!(parameters(&app, id), before);
}

#[test]
fn the_lower_half_of_a_cell_lands_after_it() {
    let (mut app, id, keys) = grouped();
    let (gain, slope) = (&keys["/all/tilt/gain"], &keys["/all/tilt/slope"]);
    let from = title(&app, id, gain);
    let near = Point::new(from.x, from.y + 6.0);
    let onto = lower(&app, id, slope);
    let mut interaction = Interaction::new();
    drag(&mut interaction, &mut app, id, from, &[near, onto, onto]);
    assert_eq!(
        parameters(&app, id),
        [
            "/all/tilt/slope",
            "/all/tilt/gain",
            "/all/tilt/angle",
            "/all/bg/gain"
        ]
    );
}

#[test]
fn a_drag_stays_within_its_kind_and_its_group() {
    let (mut app, id, keys) = grouped();
    let before = (events(&app, id), parameters(&app, id));
    let setup = steps(&mut app);
    let angle = &keys["/all/tilt/angle"];
    let from = title(&app, id, angle);
    let near = Point::new(from.x, from.y + 6.0);
    let gain = title(&app, id, &keys["/all/tilt/gain"]);
    // Over TILT's `gain` it would land; over BG's `gain` (another group) or TILT's `stop` (an
    // event) it lands nowhere, and a release there moves nothing.
    for other in ["/all/bg/gain", "/all/tilt/stop"] {
        let elsewhere = title(&app, id, &keys[other]);
        let mut interaction = Interaction::new();
        drag(
            &mut interaction,
            &mut app,
            id,
            from,
            &[near, gain, gain, elsewhere, elsewhere],
        );
        assert_eq!((events(&app, id), parameters(&app, id)), before, "{other}");
        assert_eq!(steps(&mut app), setup, "{other}");
    }
    let (_, t) = surface(&app, id).unwrap();
    let key = |path: &str| &keys[path];
    assert!(reorder::accepts(
        t,
        key("/all/tilt/angle"),
        key("/all/tilt/slope")
    ));
    assert!(!reorder::accepts(
        t,
        key("/all/tilt/angle"),
        key("/all/bg/gain")
    ));
    assert!(!reorder::accepts(
        t,
        key("/all/tilt/angle"),
        key("/all/tilt/stop")
    ));
    assert!(!reorder::accepts(
        t,
        key("/all/tilt/start"),
        key("/all/bg/start")
    ));
    assert!(!reorder::accepts(
        t,
        key("/all/tilt/angle"),
        key("/all/tilt/angle")
    ));
    assert!(reorder::accepts(
        t,
        key("/all/tilt/stop"),
        key("/all/tilt/start")
    ));
    // Landing just after the entry before it leaves it where it is.
    let stay = Landing {
        beside: key("/all/tilt/slope").clone(),
        after: true,
    };
    assert_eq!(reorder::destination(t, key("/all/tilt/angle"), &stay), None);
}

#[test]
fn leaving_the_face_or_pressing_escape_lands_nothing() {
    let (mut app, id, keys) = grouped();
    let before = parameters(&app, id);
    let angle = &keys["/all/tilt/angle"];
    let from = title(&app, id, angle);
    let near = Point::new(from.x, from.y + 6.0);
    let gain = title(&app, id, &keys["/all/tilt/gain"]);
    let away = Point::new(990.0, 890.0);
    let mut interaction = Interaction::new();
    drag(
        &mut interaction,
        &mut app,
        id,
        from,
        &[near, gain, gain, away, away],
    );
    assert_eq!(parameters(&app, id), before);
    let mut interaction = Interaction::new();
    input(&mut interaction, &mut app, id, button(true), from);
    for point in [near, gain, gain] {
        input(&mut interaction, &mut app, id, moved(point), point);
    }
    assert!(app.device_chain.entry_drag.is_some());
    let _ = crate::update::update(&mut app, Message::CancelField);
    assert!(app.device_chain.entry_drag.is_none());
    input(&mut interaction, &mut app, id, button(false), gain);
    assert_eq!(parameters(&app, id), before);
}

#[test]
fn a_click_on_a_title_selects_and_the_bang_still_fires_without_a_drag() {
    let (mut app, id, keys) = grouped();
    let before = (events(&app, id), parameters(&app, id));
    let setup = steps(&mut app);
    let slope = &keys["/all/tilt/slope"];
    let at = title(&app, id, slope);
    let mut interaction = Interaction::new();
    drag(&mut interaction, &mut app, id, at, &[]);
    assert_eq!(selected(&app, id).as_ref(), Some(slope));
    assert!(app.device_chain.entry_drag.is_none());
    // A small wobble under the threshold is still a click.
    let wobble = Point::new(at.x + 2.0, at.y + 1.0);
    drag(&mut interaction, &mut app, id, at, &[wobble, wobble]);
    assert_eq!((events(&app, id), parameters(&app, id)), before);
    assert_eq!(steps(&mut app), setup);
    // The bang beside an event's title fires and selects, and arms no drag.
    let stop = &keys["/all/tilt/stop"];
    let (_, index) = index_of(&app, id, stop);
    let bang = bang(&app, id, index).center();
    input(&mut interaction, &mut app, id, button(true), bang);
    assert!(app.device_chain.entry_drag.is_none());
    assert_eq!(selected(&app, id).as_ref(), Some(stop));
    input(&mut interaction, &mut app, id, button(false), bang);
}

#[test]
fn collapsed_nothing_drags() {
    let (mut app, id, keys) = grouped();
    let angle = &keys["/all/tilt/angle"];
    let gain = title(&app, id, &keys["/all/tilt/gain"]);
    let from = title(&app, id, angle);
    act(&mut app, Action::Fold(id));
    assert!(!app.project().device(id).unwrap().1.expanded);
    let before = parameters(&app, id);
    let mut interaction = Interaction::new();
    let near = Point::new(from.x, from.y + 6.0);
    drag(&mut interaction, &mut app, id, from, &[near, gain, gain]);
    assert!(app.device_chain.entry_drag.is_none());
    assert_eq!(parameters(&app, id), before);
}

#[test]
fn two_surfaces_sharing_the_definition_both_show_the_new_order_quietly() {
    let (mut app, id, keys) = grouped();
    let track = app.project().device(id).unwrap().0.id;
    crate::edit_actions::run_edit(
        &mut app,
        EngineCommand::Edit(ProjectEdit::AddDevice {
            track,
            kind: qtable_engine::model::NewDevice::Surface,
            at: None,
        }),
    );
    let other = app.project().track(track).unwrap().devices[1].id;
    let definition = app.project().device(id).unwrap().1.definition_id().unwrap();
    crate::edit_actions::run_edit(
        &mut app,
        EngineCommand::Edit(ProjectEdit::EditSurface {
            device: other,
            edit: SurfaceEdit::UseDefinition(definition),
        }),
    );
    crate::device_chain::reconcile(&mut app);
    let setup = steps(&mut app);
    let from = title(&app, id, &keys["/all/tilt/angle"]);
    let near = Point::new(from.x, from.y + 6.0);
    let onto = title(&app, id, &keys["/all/tilt/gain"]);
    let mut interaction = Interaction::new();
    drag(&mut interaction, &mut app, id, from, &[near, onto, onto]);
    let moved = [
        "/all/tilt/angle",
        "/all/tilt/gain",
        "/all/tilt/slope",
        "/all/bg/gain",
    ];
    assert_eq!(parameters(&app, id), moved);
    assert_eq!(parameters(&app, other), moved);
    // Quiet, like the other edits beside the Definition row (decided 2026-12-09).
    assert_eq!(app.status.message(), None);
    assert_eq!(steps(&mut app), setup + 1);
}

#[test]
fn the_clip_editor_lists_the_events_in_their_new_order() {
    let (mut app, id, keys) = grouped();
    let track = app.project().device(id).unwrap().0.id;
    let rows = |app: &App| -> Vec<EntryKey> {
        app.project()
            .track(track)
            .unwrap()
            .event_refs(&app.project().definitions)
            .map(|r| r.key)
            .collect()
    };
    let stop = &keys["/all/tilt/stop"];
    let start = &keys["/all/tilt/start"];
    let from = title(&app, id, stop);
    let near = Point::new(from.x, from.y + 6.0);
    let onto = title(&app, id, start);
    let mut interaction = Interaction::new();
    drag(&mut interaction, &mut app, id, from, &[near, onto, onto]);
    assert_eq!(
        rows(&app),
        [stop.clone(), start.clone(), keys["/all/bg/start"].clone()]
    );
    // The clip editor's rows are the track's events, in this order, before any envelope.
    let clip = qtable_engine::model::Clip::new(
        qtable_engine::model::ClipId(99),
        "C",
        qtable_engine::model::BeatTime(3840),
        qtable_engine::model::LIVE_CLIP_PALETTE[0],
    )
    .unwrap();
    let displayed = crate::inspector::event_editor::lanes::displayed(
        &app.project().definitions,
        app.project().track(track),
        &clip,
    );
    let shown: Vec<_> = displayed
        .iter()
        .map(|row| match row {
            crate::inspector::event_editor::lanes::Identity::Event(e) => e.key.clone(),
            _ => unreachable!(),
        })
        .collect();
    assert_eq!(shown, rows(&app));
}

/// A tap whose press and release reach the widgets in one batch, as a trackpad's tap often
/// does: both events go to the tree built before the press armed the drag. The subscription's
/// message for each follows.
fn tap(interaction: &mut Interaction, app: &mut App, id: DeviceId, at: Point) {
    interaction.batch(app, id, &[(button(true), at), (button(false), at)]);
    for event in [button(true), button(false)] {
        if let Some(message) = crate::window_event(event, iced::event::Status::Ignored) {
            let task = crate::update::update(app, message);
            interaction.task(app, id, task);
        }
    }
}

#[test]
fn a_tap_on_a_title_then_moves_with_the_button_up_drag_nothing() {
    // Tour of v4.4.0 (2026-12-19): after a tap on a parameter's or an event's title, moving the
    // pointer with the button up dragged the entry, and the next click dropped it there.
    let (mut app, id, keys) = grouped();
    let before = (events(&app, id), parameters(&app, id));
    let setup = steps(&mut app);
    for (tapped, over, elsewhere) in [
        ("/all/tilt/angle", "/all/tilt/gain", "/all/tilt/slope"),
        ("/all/tilt/stop", "/all/tilt/start", "/all/tilt/start"),
    ] {
        let key = &keys[tapped];
        let at = title(&app, id, key);
        let over = title(&app, id, &keys[over]);
        let mut interaction = Interaction::new();
        input(&mut interaction, &mut app, id, moved(at), at);
        tap(&mut interaction, &mut app, id, at);
        // The tap selects, as a click on the title always has, and leaves no drag armed.
        assert_eq!(selected(&app, id).as_ref(), Some(key), "{tapped}");
        assert!(app.device_chain.entry_drag.is_none(), "{tapped}");
        // The button up, the pointer wanders over another title of its kind.
        let near = Point::new(at.x, at.y + 6.0);
        for point in [near, over, over] {
            input(&mut interaction, &mut app, id, moved(point), point);
        }
        assert!(app.device_chain.entry_drag.is_none(), "{tapped}");
        // A later click elsewhere is a click there, not the drop of the tapped entry.
        let elsewhere = title(&app, id, &keys[elsewhere]);
        drag(&mut interaction, &mut app, id, elsewhere, &[]);
        assert_eq!((events(&app, id), parameters(&app, id)), before, "{tapped}");
    }
    assert_eq!(steps(&mut app), setup);
    // After a tap, a press, move and release still reorders.
    let (angle, gain) = (&keys["/all/tilt/angle"], &keys["/all/tilt/gain"]);
    let from = title(&app, id, angle);
    let onto = title(&app, id, gain);
    let mut interaction = Interaction::new();
    tap(&mut interaction, &mut app, id, from);
    let near = Point::new(from.x, from.y + 6.0);
    drag(&mut interaction, &mut app, id, from, &[near, onto, onto]);
    assert_eq!(
        parameters(&app, id),
        [
            "/all/tilt/angle",
            "/all/tilt/gain",
            "/all/tilt/slope",
            "/all/bg/gain"
        ]
    );
    assert_eq!(steps(&mut app), setup + 1);
}
