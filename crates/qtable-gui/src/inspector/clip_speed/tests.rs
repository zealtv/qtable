use super::*;
use crate::control::time_axis::Window as Zoom;
use crate::control_focus::{ControlOwner, View};
use crate::device_chain::typing_tests::Window;
use crate::drafts::{ClipField, ControlId, DraftKey};
use crate::grid::Selection as Slot;
use crate::inspector::Message;
use crate::inspector::event_editor::{Action, ClipKey, content, lanes, reconcile, test_event};
use crate::messages::Message as Root;
use crate::undo::Step;
use qtable_engine::model::{Clip, EventRef};

const BAR: u64 = 3840;

/// Two clips of a bar on one track, the first shown.
fn setup() -> (App, TrackId) {
    let engine = qtable_engine::engine::Engine::new(crate::files::new_project()).unwrap();
    let mut app = App::new(engine, "120".into(), None);
    let track = app.project().tracks[0].id;
    for slot in 0..2 {
        let length = BeatTime(BAR);
        run(
            &mut app,
            ProjectEdit::CreateClip {
                track,
                slot,
                length,
            },
        );
    }
    show(&mut app, track, 0);
    (app, track)
}

fn run(app: &mut App, edit: ProjectEdit) {
    assert!(crate::edit_actions::run_edit(app, Command::Edit(edit)));
    crate::gesture_steps::boundary(app);
}

fn show(app: &mut App, track: TrackId, slot: usize) {
    app.selection.clip = Some(Slot { track, slot });
    reconcile(app);
}

fn clip(app: &App, track: TrackId, slot: usize) -> &Clip {
    app.project().clip(track, slot).unwrap()
}

fn key(app: &App, track: TrackId, slot: usize) -> ClipKey {
    ClipKey {
        track,
        slot,
        id: clip(app, track, slot).id,
        epoch: app.clip_view.editor.epoch,
    }
}

/// A hit of an event of its own at each of `times`, in the first clip.
fn hits(app: &mut App, track: TrackId, times: &[u64]) -> EventRef {
    let event = test_event(app, track, "/x").unwrap();
    let key = key(app, track, 0);
    for &time in times {
        let add = Action::Add(key, BeatTime(time), event.clone().into());
        let _ = crate::update::update(app, Root::Inspector(Message::Timeline(add)));
    }
    crate::gesture_steps::boundary(app);
    assert_eq!(clip(app, track, 0).events.len(), times.len());
    event
}

/// A press and its release, which ends the undo step.
fn speed(app: &mut App, track: TrackId, change: SpeedChange) {
    held(app, track, change);
    crate::gesture_steps::boundary(app);
}

/// A press with no release yet, as a held Return sends again and again.
fn held(app: &mut App, track: TrackId, change: SpeedChange) {
    let press = Message::Speed(track, 0, change);
    let _ = crate::update::update(app, Root::Inspector(press));
    reconcile(app);
}

fn step(app: &mut App, step: Step) {
    let _ = crate::undo::update(app, step);
    reconcile(app);
}

fn select(app: &mut App, track: TrackId, slot: usize, event: &EventRef) {
    let key = key(app, track, slot);
    let lanes = vec![lanes::Identity::Event(event.clone())];
    let range = BeatTime(960)..BeatTime(1920);
    let selection = content::Selection::time(key, range, lanes);
    app.clip_view.editor.content = Some(selection);
}

fn zoom(app: &mut App, track: TrackId, slot: usize, start: f64, visible: f64) {
    let id = clip(app, track, slot).id;
    let window = Some(Zoom { start, visible });
    app.clip_view.editor.zooms.set(track, id, window);
}

/// The clip's window as the editor draws it.
fn shown(app: &App, track: TrackId, slot: usize) -> Option<(f64, f64)> {
    let clip = clip(app, track, slot);
    let extent = crate::inspector::clip_markers::extent(clip, app.project().time_signature);
    let window = app.clip_view.editor.zooms.window(track, clip.id, extent)?;
    Some((window.start, window.visible))
}

#[test]
fn the_buttons_halve_and_double_the_speed_of_the_clip_shown() {
    let (mut app, track) = setup();
    hits(&mut app, track, &[960]);
    let mut window = Window::new(app);
    let button = |name| ControlId::action(View::Clip, name, ControlOwner::ClipSlot(track, 0));
    let times = |window: &Window| {
        let clip = clip(&window.app, track, 0);
        (clip.events[0].position.ticks(), clip.end.ticks())
    };
    for (name, after, label) in [
        ("half-speed", (1920, 2 * BAR), "Half Speed"),
        ("double-speed", (960, BAR), "Double Speed"),
        ("double-speed", (480, BAR / 2), "Double Speed"),
    ] {
        let at = window.bounds(button(name)).center();
        window.click(at);
        window.rest();
        crate::gesture_steps::boundary(&mut window.app);
        assert_eq!(times(&window), after, "{name}");
        assert_eq!(window.app.engine.undo_label(), Some(label));
        assert_eq!(window.app.status.message(), None, "nothing was rounded");
    }
    assert_eq!(clip(&window.app, track, 1).end, BeatTime(BAR));
}

#[test]
fn the_two_buttons_stand_level_and_equal_in_the_box() {
    let (app, track) = setup();
    let window = Window::new(app);
    let button = |name| {
        window.bounds(ControlId::action(
            View::Clip,
            name,
            ControlOwner::ClipSlot(track, 0),
        ))
    };
    let (half, double, wide) = (button("half-speed"), button("double-speed"), button("loop"));
    assert_eq!((half.y, half.size()), (double.y, double.size()));
    assert!(half.x + half.width < double.x);
    assert_eq!(half.x, wide.x);
    assert_eq!(double.x + double.width, wide.x + wide.width);
}

#[test]
fn double_speed_says_how_many_times_it_rounded() {
    let (mut app, track) = setup();
    hits(&mut app, track, &[1, 961, 1920]);
    speed(&mut app, track, SpeedChange::Double);
    assert_eq!(
        app.status.message(),
        Some("Moved 2 hits half a tick earlier, to whole ticks")
    );
}

#[test]
fn a_refusal_names_the_button_and_drops_nothing() {
    let (mut app, track) = setup();
    let event = hits(&mut app, track, &[960]);
    let mut markers = clip(&app, track, 0).region();
    markers.end = BeatTime(BAR - 1);
    run(
        &mut app,
        ProjectEdit::SetClipMarkers {
            track,
            slot: 0,
            markers,
        },
    );
    reconcile(&mut app);
    select(&mut app, track, 0, &event);
    zoom(&mut app, track, 0, 960.0, 960.0);
    let draft = DraftKey::clip(track, 0, ClipField::HitChance { event: 0 });
    app.drafts.values.insert(draft, "5".into());
    let revision = app.project_revision();
    speed(&mut app, track, SpeedChange::Double);
    assert_eq!(app.project_revision(), revision);
    assert_eq!(
        app.status.message(),
        Some("Double Speed: the clip's End can't be halved exactly")
    );
    assert!(app.clip_view.editor.content.is_some());
    assert_eq!(app.drafts.values[&draft], "5");
    assert_eq!(shown(&app, track, 0), Some((960.0, 960.0)));
}

/// A selection is kept as times and a hit's draft as its index: after a press either could name
/// another hit, and the next Delete or Return would change that one.
#[test]
fn a_press_drops_the_selection_and_the_drafts_and_so_does_its_undo() {
    let (mut app, track) = setup();
    let event = hits(&mut app, track, &[960, 1920]);
    select(&mut app, track, 0, &event);
    let draft = DraftKey::clip(track, 0, ClipField::HitChance { event: 0 });
    app.drafts.values.insert(draft, "5".into());
    speed(&mut app, track, SpeedChange::Half);
    assert_eq!(app.clip_view.editor.content, None);
    assert!(!app.drafts.values.contains_key(&draft));
    for history in [Step::Undo, Step::Redo] {
        select(&mut app, track, 0, &event);
        step(&mut app, history);
        assert_eq!(app.clip_view.editor.content, None, "{history:?}");
    }
}

#[test]
fn the_zoom_shows_the_same_content_after_a_press_an_undo_and_a_redo() {
    let (mut app, track) = setup();
    zoom(&mut app, track, 0, 960.0, 1920.0);
    zoom(&mut app, track, 1, 480.0, 960.0);
    speed(&mut app, track, SpeedChange::Half);
    assert_eq!(shown(&app, track, 0), Some((1920.0, 3840.0)));
    step(&mut app, Step::Undo);
    assert_eq!(shown(&app, track, 0), Some((960.0, 1920.0)));
    step(&mut app, Step::Redo);
    assert_eq!(shown(&app, track, 0), Some((1920.0, 3840.0)));
    speed(&mut app, track, SpeedChange::Double);
    speed(&mut app, track, SpeedChange::Double);
    assert_eq!(shown(&app, track, 0), Some((480.0, 960.0)));
    assert_eq!(shown(&app, track, 1), Some((480.0, 960.0)), "another clip");
}

#[test]
fn a_clip_shown_whole_stays_shown_whole() {
    let (mut app, track) = setup();
    for change in [SpeedChange::Half, SpeedChange::Double, SpeedChange::Double] {
        speed(&mut app, track, change);
        assert_eq!(shown(&app, track, 0), None, "{change:?}");
    }
}

#[test]
fn an_undo_drops_no_selection_but_in_the_clip_whose_speed_it_changes() {
    let (mut app, track) = setup();
    let event = hits(&mut app, track, &[960]);
    let markers = |app: &mut App| {
        let mut markers = clip(app, track, 0).region();
        markers.end = BeatTime(BAR / 2);
        let edit = ProjectEdit::SetClipMarkers {
            track,
            slot: 0,
            markers,
        };
        run(app, edit);
        reconcile(app);
    };
    // Another edit that moves the End: the times inside stay, and so do the zoom and selection.
    markers(&mut app);
    zoom(&mut app, track, 0, 960.0, 960.0);
    select(&mut app, track, 0, &event);
    step(&mut app, Step::Undo);
    assert!(app.clip_view.editor.content.is_some());
    assert_eq!(shown(&app, track, 0), Some((960.0, 960.0)));
    // The first clip's speed, undone while the second is shown.
    speed(&mut app, track, SpeedChange::Half);
    show(&mut app, track, 1);
    select(&mut app, track, 1, &event);
    step(&mut app, Step::Undo);
    assert!(app.clip_view.editor.content.is_some());
    assert_eq!(shown(&app, track, 0), Some((960.0, 960.0)));
}

/// Repeats of a held key are one undo step, whatever the number of presses in it.
#[test]
fn an_undo_of_several_presses_at_once_takes_the_zoom_all_the_way_back() {
    let (mut app, track) = setup();
    zoom(&mut app, track, 0, 960.0, 1920.0);
    for _ in 0..3 {
        held(&mut app, track, SpeedChange::Half);
    }
    crate::gesture_steps::boundary(&mut app);
    assert_eq!(clip(&app, track, 0).end, BeatTime(8 * BAR));
    assert_eq!(shown(&app, track, 0), Some((7680.0, 15360.0)));
    step(&mut app, Step::Undo);
    assert_eq!(clip(&app, track, 0).end, BeatTime(BAR));
    assert_eq!(shown(&app, track, 0), Some((960.0, 1920.0)));
}
