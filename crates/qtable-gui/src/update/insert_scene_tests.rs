//! Insert Scene follows Live 12.1 (observed 2026-12-11): below the selected scene or clip slot,
//! the new scene selected, and one undo step. With neither selected it goes last.
use super::update;
use crate::{
    app::App,
    grid,
    messages::{EditMessage, Message},
    undo::Step,
};
use qtable_engine::{
    edit::ProjectEdit,
    engine::{Command, Engine},
    model::{FollowAction, Project, Scene, SceneId, Tempo, TrackId},
};

fn send(app: &mut App, action: grid::Action) {
    let _ = update(app, Message::Grid(action));
}

fn insert(app: &mut App) {
    let _ = update(app, Message::Edit(EditMessage::AddScene));
}

/// Four scenes (the third named "Intro", with a tempo) and two tracks, nothing selected.
fn app() -> App {
    let project = Project {
        scenes: [(1, "Scene 1"), (2, "Scene 2"), (3, "Intro"), (4, "Scene 4")]
            .into_iter()
            .map(|(id, name)| Scene::new(SceneId(id), name))
            .collect(),
        tracks: (1..=2)
            .map(|id| qtable_engine::model::Track::new(TrackId(id), format!("T{id}"), 4))
            .collect(),
        ..Project::default()
    };
    App::new(Engine::new(project).unwrap(), String::new(), None)
}

fn names(app: &App) -> Vec<String> {
    app.project()
        .scenes
        .iter()
        .map(|s| s.name.clone())
        .collect()
}

fn ids(app: &App) -> Vec<u64> {
    app.project().scenes.iter().map(|s| s.id.0).collect()
}

#[test]
fn a_selected_scene_gets_the_new_scene_below_it_and_it_becomes_the_selection() {
    let mut app = app();
    send(&mut app, grid::Action::SelectScene(SceneId(2)));
    insert(&mut app);
    assert_eq!(ids(&app), [1, 2, 5, 3, 4]);
    assert_eq!(app.selection.scene, Some(SceneId(5)));
    assert_eq!(app.selection.scenes.members, [SceneId(5)]);
}

#[test]
fn a_selected_clip_slot_gets_the_new_scene_below_its_row_and_the_new_slot_selected() {
    let mut app = app();
    send(&mut app, grid::Action::SelectScene(SceneId(4)));
    send(&mut app, grid::Action::Select(TrackId(2), 1));
    insert(&mut app);
    assert_eq!(ids(&app), [1, 2, 5, 3, 4]);
    assert_eq!(
        app.selection.clip,
        Some(grid::Selection {
            track: TrackId(2),
            slot: 2
        })
    );
    assert_eq!(app.selection.scene, None);
}

#[test]
fn several_selected_scenes_get_the_new_scene_below_the_lowest_and_collapse_to_it() {
    let mut app = app();
    // Not contiguous, and not in click order: the lowest row decides.
    send(&mut app, grid::Action::SelectScene(SceneId(3)));
    app.selection
        .scenes
        .set(vec![SceneId(1), SceneId(3)], Some(SceneId(3)));
    insert(&mut app);
    assert_eq!(ids(&app), [1, 2, 3, 5, 4]);
    assert_eq!(app.selection.scenes.members, [SceneId(5)]);
}

#[test]
fn with_only_a_track_header_selected_the_scene_goes_last_and_is_selected() {
    let mut app = app();
    send(&mut app, grid::Action::SelectTrack(TrackId(2), false));
    insert(&mut app);
    assert_eq!(ids(&app), [1, 2, 3, 4, 5]);
    assert_eq!(app.selection.scene, Some(SceneId(5)));
    assert!(app.selection.tracks.is_empty());
}

#[test]
fn with_nothing_selected_the_scene_goes_last_and_is_selected() {
    let mut app = app();
    insert(&mut app);
    assert_eq!(ids(&app), [1, 2, 3, 4, 5]);
    assert_eq!(names(&app)[4], "Scene 5");
    assert_eq!(app.selection.scene, Some(SceneId(5)));
}

#[test]
fn the_new_scene_copies_a_chosen_name_and_the_tempo_but_an_automatic_name_is_renewed() {
    let mut app = app();
    let tempo = Some(Tempo::new(133.0).unwrap());
    assert!(crate::edit_actions::run_edit(
        &mut app,
        Command::Edit(ProjectEdit::SetSceneTempo {
            scene: SceneId(3),
            tempo
        }),
    ));
    send(&mut app, grid::Action::SelectScene(SceneId(3)));
    insert(&mut app);
    assert_eq!(
        names(&app),
        ["Scene 1", "Scene 2", "Intro", "Intro", "Scene 4"]
    );
    assert_eq!(app.project().scenes[3].tempo, tempo);
    send(&mut app, grid::Action::SelectScene(SceneId(1)));
    insert(&mut app);
    // Fresh automatic name, not a second "Scene 1" mid-grid.
    assert_eq!(app.project().scenes[1].name, "Scene 6");
}

#[test]
fn one_undo_removes_the_scene_and_a_jump_still_reaches_the_same_scene() {
    let mut app = app();
    assert!(crate::edit_actions::run_edit(
        &mut app,
        Command::Edit(ProjectEdit::SetSceneFollowActions {
            scene: SceneId(1),
            follow_actions: {
                let mut f = qtable_engine::model::SceneFollowActions::default();
                f.actions.action_a = FollowAction::Jump(SceneId(3));
                f
            },
        }),
    ));
    send(&mut app, grid::Action::SelectScene(SceneId(2)));
    insert(&mut app);
    let jump = app.project().scenes[0].follow_actions.actions.action_a;
    assert_eq!(jump, FollowAction::Jump(SceneId(3)));
    let row = app.project().scenes.iter().position(|s| s.id == SceneId(3));
    assert_eq!(row, Some(3));
    let _ = crate::undo::update(&mut app, Step::Undo);
    assert_eq!(ids(&app), [1, 2, 3, 4]);
}

#[test]
fn the_right_click_menu_inserts_below_the_scene_clicked_even_after_a_clip_slot_was_selected() {
    let mut app = app();
    send(&mut app, grid::Action::SelectScene(SceneId(1)));
    send(&mut app, grid::Action::Select(TrackId(1), 3));
    send(&mut app, grid::Action::SceneMenu(SceneId(1)));
    insert(&mut app);
    assert_eq!(ids(&app), [1, 5, 2, 3, 4]);
}
