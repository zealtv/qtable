//! The display and the foot line in the whole window: what a hand and a pointer on the picture do.
use super::points::guided;
use super::tests::{collapse, set, view_of};
use super::*;
use crate::control::path_readout::{Note, Sends};
use crate::control::points_display::{Guide, placed};
use crate::control_focus::View;
use crate::device_chain::typing_tests::{self, Window};
use crate::drafts::ControlId;
use crate::inspector::message_line;
use crate::messages::Message;
use iced::{Event, Point, Rectangle, mouse};
use qtable_engine::model::{
    FieldType, NewDevice, OscAddress, OscArgument, ParticleForm, ParticleParameter as P,
    PointField, TemplateArgument,
};
use qtable_engine::points::ViewRead;
use qtable_engine::scheduler::{AutomationState, AutomationValue};

/// A window on a closed Particles device whose motion is `motion`.
fn window(motion: ParticleMotion) -> (Window, DeviceId) {
    let (mut app, id) = typing_tests::device(NewDevice::Particles);
    collapse(&mut app, id);
    set(&mut app, id, P::Motion, motion as usize as f64);
    let _ = crate::update::update(&mut app, Message::CheckFieldFocus);
    (Window::new(app), id)
}

/// Every parameter's stored value, in order.
fn stored(app: &App, id: DeviceId) -> Vec<f64> {
    P::ALL.iter().map(|&p| value(app, id, p)).collect()
}

fn value(app: &App, id: DeviceId, parameter: P) -> f64 {
    particles_of(app, id).unwrap().1.values.get(parameter)
}

/// Where the display stands in the window.
fn display(window: &Window, id: DeviceId) -> Rectangle {
    let count = DraftKey::Particles(id, ParticlesField::Parameter(P::Count));
    let count = window.bounds(ControlId::field(View::Track, count));
    let parts = layout::parts(ParticleMotion::Drift);
    let own = parts.iter().find(|p| p.parameter == P::Count).unwrap();
    let body = count.position() - own.place.position();
    layout::PICTURE + body
}

fn guide(app: &App, id: DeviceId) -> Guide {
    let (track, particles) = particles_of(app, id).unwrap();
    let device = app.project().device(id).unwrap().1;
    let motion = shown_motion(app, track, id, particles);
    let scene = super::points::scene(app, device, particles, track, motion, true);
    scene.guide.unwrap()
}

/// The cross and the node in the window.
pub(super) fn handles(window: &mut Window, id: DeviceId) -> [Point; 2] {
    let at = display(window, id);
    let (_, particles) = particles_of(&window.app, id).unwrap();
    let bounds = particles.settings.bounds;
    let room = crate::control::points_display::Room {
        x_min: bounds.x_min as f32,
        y_min: bounds.y_min as f32,
        x_max: bounds.x_max as f32,
        y_max: bounds.y_max as f32,
    };
    let on = placed(&room, &guide(&window.app, id), at.size()).unwrap();
    let corner = iced::Vector::new(at.x, at.y);
    [on.centre + corner, on.node + corner]
}

fn mouse(window: &mut Window, event: mouse::Event) {
    window.event(Event::Mouse(event));
}

fn move_to(window: &mut Window, position: Point) {
    window.cursor = position;
    mouse(window, mouse::Event::CursorMoved { position });
}

/// Press at `from`, move by each of `steps` in turn, and let go.
fn drag(window: &mut Window, from: Point, steps: &[(f32, f32)]) {
    move_to(window, from);
    mouse(window, mouse::Event::ButtonPressed(mouse::Button::Left));
    let mut at = from;
    for (x, y) in steps {
        at = Point::new(at.x + x, at.y + y);
        move_to(window, at);
    }
    mouse(window, mouse::Event::ButtonReleased(mouse::Button::Left));
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.02
}

#[test]
fn a_drag_on_the_picture_in_each_mode_sets_that_modes_values_and_is_one_undo_step() {
    for motion in ParticleMotion::ALL {
        let (mut window, id) = window(motion);
        let [x, y, radius] = guided(motion);
        let all = |window: &Window| stored(&window.app, id);
        let before = all(&window);
        // 16.8 px across and 16.75 down is a unit of the default room.
        let [centre, _] = handles(&mut window, id);
        drag(
            &mut window,
            centre,
            &[(8.4, 0.0), (8.4, 16.75), (16.8, 0.0)],
        );
        let moved = |p: P, by: f64| near(value(&window.app, id, p), before[p.index()] + by);
        assert!(
            moved(x, 2.0) && moved(y, 1.0),
            "{motion:?}: {:?}",
            all(&window)
        );
        let others = |now: &[f64], but: &[P]| {
            (P::ALL.iter())
                .filter(|p| !but.contains(p))
                .all(|p| now[p.index()] == before[p.index()])
        };
        assert!(
            others(&all(&window), &[x, y]),
            "{motion:?}: nothing else moved"
        );
        let dragged = all(&window);
        let [_, node] = handles(&mut window, id);
        // A unit towards the cross, from whichever side the node stands on.
        let [centre, _] = handles(&mut window, id);
        let step = (centre - node) * (8.4 / centre.distance(node));
        drag(&mut window, node, &[(step.x, step.y); 2]);
        let grown = value(&window.app, id, radius) - before[radius.index()];
        assert!(near(grown, -1.0), "{motion:?}: {grown}");
        // One step back for each drag, both values of the cross in one.
        window.undo();
        assert_eq!(all(&window), dragged, "{motion:?}: the ring's drag");
        window.undo();
        assert_eq!(all(&window), before, "{motion:?}: the cross's drag");
    }
}

#[test]
fn a_drag_stops_at_the_ends_of_the_ranges_and_reports_no_error() {
    let (mut window, id) = window(ParticleMotion::Drift);
    let [centre, _] = handles(&mut window, id);
    drag(&mut window, centre, &[(-300.0, -300.0)]);
    let read = |p| value(&window.app, id, p);
    assert_eq!((read(P::CentreX), read(P::CentreY)), (0.0, 0.0));
    assert_eq!(window.app.status.message(), None);
}

#[test]
fn an_axis_the_drag_leaves_alone_keeps_following_its_envelope() {
    let (mut window, id) = window(ParticleMotion::Drift);
    let track = particles_of(&window.app, id).unwrap().0;
    let following = |parameter: P, value: f64| AutomationValue {
        field: reference(track, id, parameter),
        value,
        state: AutomationState::Following,
        clip: None,
    };
    // An envelope holds each value where it is stored, so any edit of it would be an override.
    let hold = |window: &mut Window| {
        window.app.snapshot.automation =
            vec![following(P::CentreX, 3.0), following(P::CentreY, 6.0)];
    };
    hold(&mut window);
    let shown = guide(&window.app, id);
    assert_eq!(
        (shown.x, shown.y),
        (3.0, 6.0),
        "the cross follows the envelopes"
    );
    let submitted = |app: &App, parameter: P| {
        let field = reference(track, id, parameter);
        (app.parameter_gesture).just_submitted(&field, std::time::Instant::now())
    };
    // The drag starts from where the envelopes have the cross, and moves down alone.
    let id_and = |drag| Action::Handle(id, drag);
    let to = Moved::Centre {
        x: None,
        y: Some(7.0),
    };
    for step in [Drag::Taken, Drag::To(to)] {
        let _ = update(&mut window.app, id_and(step));
    }
    assert!(
        submitted(&window.app, P::CentreY),
        "an edit, which overrides its envelope"
    );
    assert!(
        !submitted(&window.app, P::CentreX),
        "no edit, so its envelope goes on"
    );
    hold(&mut window);
    let _ = update(&mut window.app, id_and(Drag::Ended(to)));
    assert_eq!(value(&window.app, id, P::CentreY), 7.0);
    assert_eq!(value(&window.app, id, P::CentreX), 5.0, "stored as before");
}

#[test]
fn a_double_click_on_a_handle_resets_what_it_stands_for() {
    let (mut window, id) = window(ParticleMotion::Orbit);
    let bounds = particles_of(&window.app, id).unwrap().1.settings.bounds;
    for (parameter, to) in [
        (P::OrbitCentreX, 3.0),
        (P::OrbitCentreY, 3.0),
        (P::OrbitRadius, 1.5),
    ] {
        set(&mut window.app, id, parameter, to);
    }
    let default = |p: P| p.spec(&bounds).default;
    let [centre, _] = handles(&mut window, id);
    window.click(centre);
    window.click(centre);
    let read = |window: &Window, p| value(&window.app, id, p);
    for parameter in [P::OrbitCentreX, P::OrbitCentreY] {
        assert_eq!(read(&window, parameter), default(parameter));
    }
    assert_eq!(read(&window, P::OrbitRadius), 1.5);
    let [_, node] = handles(&mut window, id);
    window.click(node);
    window.click(node);
    assert_eq!(read(&window, P::OrbitRadius), default(P::OrbitRadius));
}

#[test]
fn in_map_mode_and_anywhere_else_in_the_room_a_drag_changes_nothing() {
    let (mut window, id) = window(ParticleMotion::Drift);
    let before = stored(&window.app, id);
    let [centre, node] = handles(&mut window, id);
    let open = Point::new(centre.x - 45.0, centre.y);
    drag(&mut window, open, &[(20.0, 10.0)]);
    window.app.map_mode.on = true;
    for from in [centre, node] {
        drag(&mut window, from, &[(20.0, 10.0)]);
    }
    let _ = update(
        &mut window.app,
        Action::Handle(id, Drag::Ended(Moved::Ring { radius: 1.0 })),
    );
    assert_eq!(stored(&window.app, id), before);
}

/// Whether the controls the held handle stands for wear their brackets, with a button down on nothing.
fn brackets(window: &mut Window, id: DeviceId) -> bool {
    let at = display(window, id);
    // The heading beside the picture.
    move_to(window, Point::new(at.x + at.width + 20.0, at.y + 4.0));
    mouse(window, mouse::Event::ButtonPressed(mouse::Button::Left));
    let held = window.app.device_chain.particles.held;
    assert!(crate::gesture_steps::pointer_down(&window.app));
    mouse(window, mouse::Event::ButtonReleased(mouse::Button::Left));
    held.is_some()
}

#[test]
fn a_drag_dropped_before_its_release_leaves_no_brackets_behind() {
    for what in ["another mode", "Map Mode"] {
        let (mut window, id) = window(ParticleMotion::Drift);
        let [centre, _] = handles(&mut window, id);
        move_to(&mut window, centre);
        mouse(
            &mut window,
            mouse::Event::ButtonPressed(mouse::Button::Left),
        );
        move_to(&mut window, Point::new(centre.x + 10.0, centre.y));
        let held = window.app.device_chain.particles.held;
        assert_eq!(held, Some((id, Handle::Centre)), "{what}");
        if what == "Map Mode" {
            window.app.map_mode.on = true;
        } else {
            let orbit = ParticleMotion::Orbit as usize as f64;
            set(&mut window.app, id, P::Motion, orbit);
        }
        move_to(&mut window, Point::new(centre.x + 20.0, centre.y));
        mouse(
            &mut window,
            mouse::Event::ButtonReleased(mouse::Button::Left),
        );
        assert!(!brackets(&mut window, id), "{what}");
    }
    // Map Mode lets go at once, before the release.
    let (mut window, id) = window(ParticleMotion::Drift);
    window.app.device_chain.particles.held = Some((id, Handle::Ring));
    window.app.map_mode.on = true;
    let _ = update(&mut window.app, Action::Handle(id, Drag::Taken));
    assert_eq!(window.app.device_chain.particles.held, None);
}

// --- the foot line -------------------------------------------------------------------------------

/// The foot line as it reads: the name, `sends`, the address, a box per argument (`•` for the dot
/// of a point's field), and the note; or why nothing goes out.
fn reads(app: &App, id: DeviceId) -> String {
    use crate::inspector::message_line::ArgumentInk;
    let (track, particles) = particles_of(app, id).unwrap();
    let device = app.project().device(id).unwrap().1;
    let standing = super::display::standing(app, device, particles, track);
    match super::foot::line(app, device, particles, track, standing) {
        super::foot::Foot::Nothing(why) => why.to_owned(),
        super::foot::Foot::Much(much) => much,
        super::foot::Foot::Sends(line, boxed) => {
            let address: String = line.segments().iter().map(|s| s.path.as_str()).collect();
            let boxes = line.arguments.iter().map(|a| {
                let dot = if a.ink == ArgumentInk::Point {
                    "•"
                } else {
                    ""
                };
                let from = a
                    .variable
                    .as_ref()
                    .map(|v| format!("{v} "))
                    .unwrap_or_default();
                format!("[{dot}{from}{}]", a.reads())
            });
            let sends = (boxed.sends != Sends::Never).then(|| "sends".to_owned());
            let head = boxed.name.into_iter().chain(sends).chain([address]);
            let words: Vec<String> = head
                .chain(boxes)
                .chain(boxed.note.map(Note::whole))
                .collect();
            words.join(" ")
        }
    }
}

/// A playing device with `count` points in its display.
fn playing(count: usize) -> (App, DeviceId) {
    let (mut app, id) = typing_tests::device(NewDevice::Particles);
    collapse(&mut app, id);
    set(&mut app, id, P::Count, count as f64);
    show(&mut app, id, count);
    app.snapshot.playing = true;
    (app, id)
}

fn show(app: &mut App, id: DeviceId, count: usize) {
    let points: Vec<_> = (0..count)
        .map(|n| (1.0 + n as f32 * 0.5, 2.0, 0.71))
        .collect();
    app.points.absorb(id, ViewRead::View(view_of(1, &points)));
}

#[test]
fn the_foot_line_reads_the_message_and_how_much_goes_out() {
    let (mut app, id) = playing(12);
    assert_eq!(
        reads(&app, id),
        "sends /pt [•id] [•x] [•y] [•size] [1] 12 points × 25 Hz = up to 300 a second"
    );
    edit_settings(&mut app, id, None, |settings| {
        settings.form = ParticleForm::Frame;
        settings.update.address = OscAddress::Absolute("/frame".into());
        Ok(())
    });
    app.snapshot.playing = true;
    assert_eq!(
        reads(&app, id),
        "sends /frame [count 12] [•id] [•x] [•y] [•size] [1] 1 message of 61 arguments × 25 Hz"
    );
    let much = super::foot::note;
    let one = much(false, [1, 1], 5, 12.5).whole();
    assert_eq!(one, "1 point × 12.5 Hz = up to 12.5 a second");
    let three = much(false, [3, 3], 5, 33.3333).whole();
    assert_eq!(three, "3 points × 33.33 Hz = up to 100 a second");
    // Short of room, without the first noun.
    let short = |note| match note {
        Note::End { short, .. } => short,
        next => panic!("{next:?}"),
    };
    assert_eq!(
        short(much(false, [12, 12], 5, 25.0)),
        "12 × 25 Hz = up to 300 a second"
    );
    assert_eq!(short(much(true, [12, 12], 5, 25.0)), "61 arguments × 25 Hz");
}

#[test]
fn over_a_point_the_foot_line_reads_its_message_with_values_now() {
    let (mut app, id) = playing(5);
    edit_settings(&mut app, id, None, |settings| {
        settings.id_offset = 100;
        let field = |field| TemplateArgument::point(field);
        let more = [PointField::Vx, PointField::Slot];
        settings.update.arguments.extend(more.map(field));
        settings.update.arguments.push(TemplateArgument::Point {
            field: PointField::X,
            value_type: FieldType::Int,
        });
        Ok(())
    });
    app.snapshot.playing = true;
    let _ = update(&mut app, Action::Point(id, Some(4)));
    assert_eq!(
        reads(&app, id),
        "point 104 sends /pt [id 104] [x 3.00] [y 2.00] [size 0.71] [1] [•vx] [slot 4] [x 3] now"
    );
    // It moves: the line follows. It goes: the line rests again, and so it does when the pointer leaves.
    let points: Vec<_> = (0..5).map(|n| (6.5, n as f32, 1.0)).collect();
    app.points.absorb(id, ViewRead::View(view_of(2, &points)));
    assert!(reads(&app, id).contains("[x 6.50] [y 4.00] [size 1.00]"));
    show(&mut app, id, 3);
    assert!(reads(&app, id).starts_with("sends /pt [•id]"));
    let _ = update(&mut app, Action::Point(id, Some(1)));
    assert!(reads(&app, id).starts_with("point 101 sends"));
    let _ = update(&mut app, Action::Point(id, None));
    assert!(reads(&app, id).starts_with("sends /pt [•id]"));
}

/// Points that come, go and move, at a roomy width and at every short one: no box moves, nothing after one
/// does, and the same of the line is there.
#[test]
fn no_part_of_the_foot_line_moves_while_the_points_do() {
    let (mut app, id) = playing(12);
    edit_settings(&mut app, id, None, |settings| {
        settings.form = ParticleForm::Frame;
        Ok(())
    });
    let line = |app: &App| {
        let (track, particles) = particles_of(app, id).unwrap();
        let device = app.project().device(id).unwrap().1;
        let line = super::foot::line(app, device, particles, track, None);
        let super::foot::Foot::Sends(line, boxed) = line else {
            panic!("it sends")
        };
        (line, boxed)
    };
    // Whether a note stands there, for its own numbers may move in their columns and nothing follows it.
    let places = |app: &App, width: f32| {
        let (line, boxed) = line(app);
        let mut places = message_line::boxed_places(&line, boxed, width);
        let end = places
            .boxes
            .last()
            .map_or(f32::INFINITY, |(x, width)| x + width);
        let note = places.texts.iter().any(|x| *x > end);
        places.texts.retain(|x| *x <= end);
        (places, note)
    };
    for form in [ParticleForm::Frame, ParticleForm::PerPoint] {
        edit_settings(&mut app, id, None, |settings| {
            settings.form = form;
            Ok(())
        });
        app.snapshot.playing = true;
        for width in (0..700).step_by(3).map(|w| w as f32) {
            let seen = [12, 9, 2, 10].map(|count| {
                show(&mut app, id, count);
                places(&app, width)
            });
            assert!(
                seen.iter().all(|now| *now == seen[0]),
                "{form:?} {width}: {seen:?}"
            );
        }
        // The pointer on a point, which moves.
        show(&mut app, id, 5);
        let _ = update(&mut app, Action::Point(id, Some(4)));
        for width in (0..700).step_by(3).map(|w| w as f32) {
            let seen = [(0.111, 9.5, 0.7), (9.25, 1.0, 1.0), (4.0, 3.333, 0.05)].map(|at| {
                app.points.absorb(id, ViewRead::View(view_of(2, &[at; 5])));
                places(&app, width)
            });
            assert!(seen.iter().all(|now| *now == seen[0]), "{form:?} {width}");
        }
        let _ = update(&mut app, Action::Point(id, None));
    }
}

#[test]
fn while_nothing_goes_out_the_line_says_why_with_no_message() {
    let (mut app, id) = playing(3);
    app.snapshot.playing = false;
    assert_eq!(reads(&app, id), "Held: nothing is sent until Play");
    app.snapshot.playing = true;
    set(&mut app, id, P::Clear, 1.0);
    app.snapshot.playing = true;
    // Points that shrink out still send.
    assert!(reads(&app, id).starts_with("sends /pt"));
    show(&mut app, id, 0);
    assert_eq!(reads(&app, id), "Cleared: nothing is sent");
    set(&mut app, id, P::Clear, 0.0);
    set(&mut app, id, P::Count, 0.0);
    app.snapshot.playing = true;
    assert_eq!(reads(&app, id), "No points: nothing is sent");
    let toggle = crate::device_chain::Action::Toggle(id);
    let _ = crate::update::update(&mut app, Message::Device(toggle));
    app.snapshot.playing = true;
    assert_eq!(reads(&app, id), "Off: nothing is sent");
}

#[test]
fn with_no_output_to_reach_the_line_says_so_after_any_other_reason() {
    const NONE: &str = "No output: nothing is sent";
    // Main has no switch, so the track goes to an output of its own.
    let routed = |route: bool, active: bool| {
        let (mut app, id) = playing(3);
        let add = ProjectEdit::AddOutput {
            name: "Stage".into(),
            host: "127.0.0.1".into(),
            port: 9,
        };
        crate::edit_actions::run_edit(&mut app, Command::Edit(add));
        let mut project = app.project().clone();
        let own = project.outputs[0].id;
        project.outputs[0].mixer.active = active;
        project.tracks[0].route = if route {
            qtable_engine::model::Route::single(own)
        } else {
            qtable_engine::model::Route::default()
        };
        app.engine = qtable_engine::engine::Engine::new(project).unwrap();
        app.snapshot = app.engine.snapshot();
        app.snapshot.playing = true;
        (app, id)
    };
    let (app, id) = routed(true, true);
    assert!(reads(&app, id).starts_with("sends /pt"));
    for (what, route, active) in [("no output", false, true), ("its output off", true, false)] {
        let (mut app, id) = routed(route, active);
        assert_eq!(reads(&app, id), NONE, "{what}");
        let _ = update(&mut app, Action::Point(id, Some(1)));
        assert_eq!(reads(&app, id), NONE, "{what}: over a point too");
        let _ = update(&mut app, Action::Point(id, None));
        // Points that shrink out go nowhere either.
        set(&mut app, id, P::Clear, 1.0);
        app.snapshot.playing = true;
        assert_eq!(reads(&app, id), NONE, "{what}: shrinking out");
        // Every other reason comes first.
        show(&mut app, id, 0);
        assert_eq!(reads(&app, id), "Cleared: nothing is sent");
        app.snapshot.playing = false;
        assert_eq!(reads(&app, id), "Held: nothing is sent until Play");
        let strips = vec![particles_of(&app, id).unwrap().0];
        let mute = ProjectEdit::SetActive {
            strips,
            active: false,
        };
        crate::edit_actions::run_edit(&mut app, Command::Edit(mute));
        app.snapshot.playing = true;
        assert_eq!(reads(&app, id), "Muted: nothing is sent");
    }
}

#[test]
fn a_running_streams_line_stops_saying_it_sends_once_clears_last_point_has_gone() {
    use super::tests::{app_with_particles, tick_until};
    let (mut app, id) = app_with_particles();
    collapse(&mut app, id);
    let track = app.project().tracks[0].id;
    app.selection.inspector_tab = crate::inspector_panel::Tab::Track;
    app.selection.anchor = Some(track);
    let _ = crate::update::update(&mut app, Message::Play);
    tick_until(&mut app, "points that move", |app| {
        app.snapshot.playing && !app.points.dots(id).is_empty()
    });
    assert!(reads(&app, id).starts_with("sends /pt"));
    set(&mut app, id, P::Clear, 1.0);
    tick_until(&mut app, "the line to say nothing is sent", |app| {
        reads(app, id) == "Cleared: nothing is sent"
    });
    assert!(app.points.dots(id).is_empty());
    set(&mut app, id, P::Clear, 0.0);
    tick_until(&mut app, "the points to come back", |app| {
        reads(app, id).starts_with("sends /pt")
    });
}

#[test]
fn pointing_at_a_point_rings_it_and_sends_and_selects_nothing() {
    let (app, id) = playing(3);
    let mut window = Window::new(app);
    let at = display(&window, id);
    let edits = window.app.project().clone();
    show(&mut window.app, id, 3);
    window.app.snapshot.playing = true;
    // Point 2 at (2, 2), under 16.8 px a unit from the room's corner at (6, 2).
    move_to(&mut window, Point::new(at.x + 39.6, at.y + 35.5));
    let pointed = window.app.device_chain.particles.pointed;
    assert_eq!(pointed, Some((id, 2)));
    // The harness's tick read an engine that has no points: bring them back, and move off.
    show(&mut window.app, id, 3);
    move_to(&mut window, Point::new(at.x + 90.0, at.y + 90.0));
    assert_eq!(window.app.device_chain.particles.pointed, None);
    assert_eq!(*window.app.project(), edits);
    // A device that has gone leaves nothing pointed at.
    let _ = update(&mut window.app, Action::Point(id, Some(0)));
    crate::edit_actions::run_edit(
        &mut window.app,
        Command::Edit(ProjectEdit::RemoveDevices { devices: vec![id] }),
    );
    reconcile(&mut window.app);
    assert_eq!(window.app.device_chain.particles.pointed, None);
}

#[test]
fn the_values_over_a_point_have_the_types_the_message_sends() {
    let (mut app, id) = playing(3);
    let _ = update(&mut app, Action::Point(id, Some(2)));
    let (track, particles) = particles_of(&app, id).unwrap();
    let device = app.project().device(id).unwrap().1;
    let foot = super::foot::line(&app, device, particles, track, None);
    let super::foot::Foot::Sends(line, _) = foot else {
        panic!("it sends");
    };
    use crate::inspector::message_line::Value;
    let sent = line.arguments.into_iter().map(|a| a.value);
    use OscArgument::{Float, Int};
    let want = [Int(2), Float(2.0), Float(2.0), Float(0.71), Int(1)];
    assert_eq!(sent.collect::<Vec<_>>(), want.map(Value::Sent));
}
