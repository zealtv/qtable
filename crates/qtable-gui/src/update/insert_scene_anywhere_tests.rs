//! ⌘I and ⌘T as the window sends them, in a set of one scene, whatever is selected and wherever the keys go.
use crate::app::App;
use crate::control_focus::{ControlId, View};
use crate::detail_switch;
use crate::device_chain::typing_tests::Window;
use crate::drafts::{DraftKey, LfoField};
use crate::focus::Focus;
use crate::grid::Action;
use crate::messages::{EditMessage, Message};
use crate::number_box_tests::{load, send};
use crate::selection::ColumnOwner;
use iced::keyboard::{Key, Modifiers};
use qtable_engine::model::{DeviceId, ModulationRow, SceneId, Track, TrackId};

fn window() -> Window {
    Window::new(load("../../examples/modulators.qtable"))
}

fn scenes(app: &App) -> Vec<SceneId> {
    app.project().scenes.iter().map(|s| s.id).collect()
}

fn insert(window: &mut Window) {
    window.chord(Key::Character("i".into()), Modifiers::COMMAND);
}

fn tracks(app: &App) -> Vec<TrackId> {
    app.project().tracks.iter().map(|t| t.id).collect()
}

/// Everything that can be selected, by name.
fn selections(app: &App) -> Vec<(&'static str, Vec<Action>)> {
    let tracks = tracks(app);
    let main = ColumnOwner::Track(app.project().main.id);
    let output = ColumnOwner::Track(app.project().outputs[0].id);
    let first = tracks[0];
    vec![
        ("nothing", vec![]),
        ("Main's title", vec![Action::SelectColumn(main, None)]),
        (
            "the ground under Main",
            vec![Action::SelectBlankColumn(main)],
        ),
        ("a track's title", vec![Action::SelectTrack(first, false)]),
        (
            "every track's title",
            vec![
                Action::SelectTrack(first, false),
                Action::SelectTrack(*tracks.last().unwrap(), true),
            ],
        ),
        (
            "the ground under a track",
            vec![Action::SelectBlankColumn(ColumnOwner::Track(first))],
        ),
        (
            "an output's title",
            vec![Action::SelectColumn(output, None)],
        ),
        (
            "an output's slot",
            vec![Action::SelectColumn(output, Some(0))],
        ),
        ("a slot", vec![Action::Select(first, 0)]),
        (
            "a slot, then its track's title",
            vec![Action::Select(first, 0), Action::SelectTrack(first, false)],
        ),
        (
            "the scene",
            vec![Action::SelectScene(app.project().scenes[0].id)],
        ),
        (
            "the scene, launched",
            vec![Action::LaunchScene(app.project().scenes[0].id)],
        ),
    ]
}

fn insert_track(window: &mut Window) {
    window.chord(Key::Character("t".into()), Modifiers::COMMAND);
}

/// That ⌘T added one track after the others, and left the selection as it was.
fn adds_a_track(window: &mut Window, state: &str) {
    let before = tracks(&window.app);
    let selected = |app: &App| {
        let selection = &app.selection;
        (selection.clip, selection.scene, selection.tracks.clone())
    };
    let was = selected(&window.app);
    insert_track(window);
    let now = tracks(&window.app);
    assert_eq!(now.len(), before.len() + 1, "{state}");
    assert_eq!(now[..before.len()], before, "{state}: it goes last");
    assert_eq!(selected(&window.app), was, "{state}");
}

/// That ⌘I added one scene, which is in the selection, and that the grid has the keys.
fn adds_one(window: &mut Window, before: usize, state: &str) {
    insert(window);
    let app = &window.app;
    assert_eq!(scenes(app).len(), before + 1, "{state}");
    let selection = &app.selection;
    let row = crate::grid::scene_area::selected_row(
        selection.clip,
        selection.scene,
        selection.cell,
        &app.project().scenes,
    );
    assert_eq!(row, Some(before), "{state}: the new one is selected");
    assert_eq!(app.focus, Focus::Grid, "{state}");
}

/// A window for each selection with the keys in each place.
fn everywhere(mut adds: impl FnMut(&mut Window, &str)) {
    let places = [
        (Focus::Grid, detail_switch::View::Clip),
        (Focus::Detail, detail_switch::View::Clip),
        (Focus::Detail, detail_switch::View::Devices),
        (Focus::Browser, detail_switch::View::Devices),
    ];
    let states = selections(&window().app);
    for (focus, view) in places {
        for (name, actions) in &states {
            let mut window = window();
            for action in actions {
                send(&mut window.app, Message::Grid(action.clone()));
            }
            send(&mut window.app, Message::ShowDetailView(view));
            window.app.focus = focus;
            adds(&mut window, &format!("{name}, {focus:?}, {view:?}"));
        }
    }
}

#[test]
fn whatever_is_selected_and_wherever_the_keys_go_a_scene_is_added() {
    everywhere(|window, state| adds_one(window, 1, state));
}

#[test]
fn whatever_is_selected_and_wherever_the_keys_go_a_track_is_added() {
    everywhere(adds_a_track);
}

#[test]
fn a_menu_over_the_grid_closes_and_a_scene_or_a_track_is_added() {
    let mut window = window();
    let track = tracks(&window.app)[0];
    send(&mut window.app, Message::Grid(Action::HeaderMenu(track)));
    adds_one(&mut window, 1, "a track's menu");
    assert!(window.app.overlay.is_none());
    send(&mut window.app, Message::Grid(Action::HeaderMenu(track)));
    adds_a_track(&mut window, "a track's menu");
    assert!(window.app.overlay.is_none());
}

/// Clicks into the Depth of the first row of the set's first LFO and types `text` there.
fn typed_at_depth(window: &mut Window, text: &str) -> (TrackId, DeviceId, ModulationRow) {
    let of = |track: &Track| {
        let mut devices = track.devices.iter();
        devices.find_map(|d| Some((track.id, d.id, d.kind.modulation().first()?.clone())))
    };
    let found = window.app.project().tracks.iter().find_map(of).unwrap();
    let (track, lfo, row) = &found;
    send(
        &mut window.app,
        Message::Grid(Action::SelectTrack(*track, false)),
    );
    let devices = detail_switch::View::Devices;
    send(&mut window.app, Message::ShowDetailView(devices));
    let depth = DraftKey::Lfo(*lfo, LfoField::Depth(row.id));
    let at = window.bounds(ControlId::field(View::Track, depth)).center();
    window.click(at);
    window.type_text(text);
    found
}

#[test]
fn from_an_lfos_depth_what_is_typed_is_entered_and_a_scene_is_added() {
    for typed in [None, Some("4")] {
        let mut window = window();
        let (_, lfo, row) = typed_at_depth(&mut window, typed.unwrap_or_default());
        adds_one(&mut window, 1, &format!("Depth, typed {typed:?}"));
        let now = window.app.project().device(lfo).unwrap().1;
        let changed = *now.kind.modulation().first().unwrap() != row;
        assert_eq!(changed, typed.is_some(), "typed {typed:?}");
        // The keys are the grid's at once.
        insert(&mut window);
        assert_eq!(scenes(&window.app).len(), 3);
    }
}

#[test]
fn from_an_lfos_depth_what_is_typed_is_entered_and_a_track_is_added() {
    let mut window = window();
    let (_, lfo, row) = typed_at_depth(&mut window, "4");
    adds_a_track(&mut window, "Depth");
    let now = window.app.project().device(lfo).unwrap().1;
    assert_ne!(*now.kind.modulation().first().unwrap(), row);
}

#[test]
fn a_name_being_typed_is_kept_and_a_scene_or_a_track_is_added() {
    let mut window = window();
    let track = tracks(&window.app)[0];
    send(&mut window.app, Message::Grid(Action::Select(track, 0)));
    let rename = Message::Edit(EditMessage::BeginRenameHeader(track));
    let task = crate::update::update(&mut window.app, rename);
    window.task(task);
    window.type_text("Zed");
    insert(&mut window);
    assert_eq!(scenes(&window.app).len(), 2);
    assert_eq!(window.app.project().track(track).unwrap().name, "Zed");
    let rename = Message::Edit(EditMessage::BeginRenameHeader(track));
    let task = crate::update::update(&mut window.app, rename);
    window.task(task);
    window.type_text("Yod");
    adds_a_track(&mut window, "a name being typed");
    assert_eq!(window.app.project().track(track).unwrap().name, "Yod");
}

#[test]
fn a_field_that_is_refused_adds_no_scene_nor_track_and_the_status_bar_says_why() {
    let mut window = window();
    send(&mut window.app, Message::TempoChanged("fast".into()));
    insert(&mut window);
    assert_eq!(scenes(&window.app).len(), 1);
    assert!(window.app.status.message().is_some());
    let before = tracks(&window.app);
    send(&mut window.app, Message::TempoChanged("fast".into()));
    insert_track(&mut window);
    assert_eq!(tracks(&window.app), before);
    assert!(window.app.status.message().is_some());
}
