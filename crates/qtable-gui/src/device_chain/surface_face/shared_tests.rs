//! The shared-definition parts of the Surface editor (decided 2026-12-06).
use super::shared;
use super::*;
use crate::control_focus::{ControlOwner, View};
use crate::drafts::ControlId;
use crate::messages::Message;
use qtable_engine::edit::{NewSurface, PlacedDefinition};
use qtable_engine::engine::Engine;
use qtable_engine::model::NewDevice;

/// A one-track set with one Surface, selected and shown.
fn app() -> (App, DeviceId) {
    let mut app = App::new(
        Engine::new(crate::files::new_project()).unwrap(),
        "120".into(),
        None,
    );
    let track = app.project().tracks[0].id;
    let _ = crate::update::update(
        &mut app,
        Message::Grid(crate::grid::Action::SelectTrack(track, false)),
    );
    crate::edit_actions::run_edit(
        &mut app,
        Command::Edit(ProjectEdit::AddDevice {
            track,
            kind: NewDevice::Surface,
            at: None,
        }),
    );
    super::super::reconcile(&mut app);
    let id = app.project().track(track).unwrap().devices[0].id;
    (app, id)
}

fn act(app: &mut App, action: Action) {
    let _ = crate::update::update(
        app,
        Message::Device(crate::device_chain::Action::Surface(action)),
    );
}

#[test]
fn the_definition_row_shows_only_once_another_surface_uses_the_definition() {
    let (mut app, id) = app();
    let alone = shared::header(&app, id).unwrap();
    assert_eq!(alone.users, 1);
    assert!(
        !alone.is_shared(),
        "a sole user's definition says nothing beside the device's own title"
    );

    let copy = linked(&mut app, id);
    let both = shared::header(&app, id).unwrap();
    assert_eq!(both.users, 2);
    assert!(both.is_shared());
    assert_eq!(both.used_by(), "used by 2 Surfaces");
    assert!(shared::header(&app, copy).unwrap().is_shared());
}

#[test]
fn an_edit_beside_the_row_stays_quiet_and_one_made_away_from_it_says_what_it_reached() {
    let (mut app, id) = app();
    let _copy = linked(&mut app, id);

    // From the editor: the row already says "used by 2 Surfaces".
    act(&mut app, Action::Add(id, false));
    assert_eq!(app.status.message(), None);

    // From elsewhere (a clip's lane, say): nothing on screen says it, so the status bar does.
    let edit =
        ProjectEdit::edit_definition_of(app.project(), id, DefinitionEdit::Rename("Cue".into()))
            .unwrap();
    crate::edit_actions::run_edit_report(&mut app, Command::Edit(edit), None).unwrap();
    assert_eq!(
        app.status.message(),
        Some("Edited the definition shared by 2 Surfaces")
    );
}

/// Runs a command as its own undo step.
fn step(app: &mut App, edit: ProjectEdit) {
    crate::gesture_steps::boundary(app);
    assert!(crate::edit_actions::run_edit(app, Command::Edit(edit)));
    crate::gesture_steps::boundary(app);
}

/// A second Surface on the shown track that shares the first's definition.
fn linked(app: &mut App, id: DeviceId) -> DeviceId {
    let track = app.project().device(id).unwrap().0.id;
    let definition = definition(app, id);
    step(
        app,
        ProjectEdit::PlaceSurfaces {
            definitions: vec![],
            surfaces: vec![NewSurface {
                track,
                definition: PlacedDefinition::Existing(definition),
                path: qtable_engine::model::Path::default(),
                at: None,
            }],
        },
    );
    app.project()
        .track(track)
        .unwrap()
        .devices
        .last()
        .unwrap()
        .id
}

fn rows(app: &App, id: DeviceId) -> Vec<(String, bool)> {
    crate::device_chain::menu_entries(app, id)
        .into_iter()
        .filter_map(|e| match e {
            crate::context_menu::Entry::Command { label, enabled, .. } => {
                Some((label.to_owned(), enabled))
            }
            _ => None,
        })
        .collect()
}

fn row(app: &App, id: DeviceId, label: &str) -> bool {
    rows(app, id)
        .into_iter()
        .find(|(l, _)| l == label)
        .unwrap_or_else(|| panic!("no {label} row"))
        .1
}

fn used(app: &App, id: DeviceId) -> usize {
    shared::header(app, id).unwrap().users
}

fn definition(app: &App, id: DeviceId) -> DefinitionId {
    shared::definition_of(app, id).unwrap()
}

use qtable_engine::model::DefinitionId;

#[test]
fn a_surface_menu_offers_the_definition_commands_as_the_use_count_allows() {
    let (mut app, id) = app();
    assert!(
        !row(&app, id, "Make Unique"),
        "a sole user has nothing to unlink from"
    );
    assert!(
        !row(&app, id, "Use Definition…"),
        "with one definition in the set there is no other to use"
    );
    let copy = linked(&mut app, id);
    assert!(row(&app, id, "Make Unique"));
    assert!(row(&app, copy, "Make Unique"));
    assert!(
        !row(&app, id, "Use Definition…"),
        "both Targets use the only definition"
    );
}

#[test]
fn duplicate_gives_the_copy_a_definition_of_its_own() {
    let (mut app, id) = app();
    app.selection.devices = vec![id];
    crate::gesture_steps::boundary(&mut app);
    let _ = crate::device_chain::shortcut(&mut app, crate::clip_shortcuts::Shortcut::Duplicate);
    assert_eq!(
        used(&app, id),
        1,
        "Duplicate gives the copy its own definition"
    );
    assert_eq!(app.project().definitions.len(), 2);
    assert_eq!(
        app.selection.devices.len(),
        1,
        "the new copy is the selection"
    );
    assert_ne!(app.selection.devices[0], id);
}

#[test]
fn make_unique_unlinks_this_surface_and_undo_relinks_it() {
    let (mut app, id) = app();
    let copy = linked(&mut app, id);
    act(&mut app, Action::Add(id, false));
    let shared_definition = definition(&app, id);
    crate::gesture_steps::boundary(&mut app);

    act(&mut app, Action::MakeUnique(copy));
    assert_ne!(definition(&app, copy), shared_definition);
    assert_eq!(definition(&app, id), shared_definition);
    assert_eq!(used(&app, id), 1);
    assert_eq!(used(&app, copy), 1);
    assert_eq!(
        surface(&app, copy).unwrap().1.events().len(),
        1,
        "the copy keeps the entries it had"
    );
    assert_eq!(
        app.status.message(),
        Some("This Surface now has a definition of its own")
    );

    let _ = crate::undo::update(&mut app, crate::undo::Step::Undo);
    assert_eq!(definition(&app, copy), shared_definition);
    assert_eq!(used(&app, id), 2);
}

#[test]
fn use_definition_lists_the_others_and_points_the_surface_at_the_choice() {
    let (mut app, id) = app();
    // A second Surface holds a definition of its own, named so the list can show it.
    let track = app.project().device(id).unwrap().0.id;
    step(
        &mut app,
        ProjectEdit::AddDevice {
            track,
            kind: NewDevice::Surface,
            at: None,
        },
    );
    let other = app.project().track(track).unwrap().devices[1].id;
    let edit = ProjectEdit::edit_definition_of(
        app.project(),
        other,
        DefinitionEdit::Rename("Lights".into()),
    )
    .unwrap();
    step(&mut app, edit);
    let lights = definition(&app, other);
    assert!(row(&app, id, "Use Definition…"));

    let labels: Vec<_> = shared::choice_entries(&app, id)
        .into_iter()
        .filter_map(|e| match e {
            crate::context_menu::Entry::Choice { label, .. } => Some(label),
            _ => None,
        })
        .collect();
    assert_eq!(labels.len(), 1, "every definition but the Target's own");
    assert!(labels[0].starts_with("Lights (on "), "{labels:?}");

    act(&mut app, Action::UseDefinition(id, lights));
    assert_eq!(definition(&app, id), lights);
    assert_eq!(used(&app, id), 2);
    assert_eq!(
        app.project().definitions.len(),
        1,
        "the definition the Target left had no other user, so it went"
    );
}

#[test]
fn the_choice_list_stops_at_a_cap_and_says_how_many_it_leaves_out() {
    let (mut app, id) = app();
    let track = app.project().device(id).unwrap().0.id;
    for _ in 0..16 {
        step(
            &mut app,
            ProjectEdit::AddDevice {
                track,
                kind: NewDevice::Surface,
                at: None,
            },
        );
    }
    let choices: Vec<_> = shared::choice_entries(&app, id)
        .into_iter()
        .filter_map(|e| match e {
            crate::context_menu::Entry::Choice { label, .. } => Some(label),
            _ => None,
        })
        .collect();
    assert_eq!(choices.len(), 15, "fourteen definitions and the note");
    assert_eq!(choices.last().unwrap(), "2 more not listed");
}

#[test]
fn renaming_from_the_header_renames_every_user() {
    let (mut app, id) = app();
    let copy = linked(&mut app, id);
    let key = DraftKey::Surface(id, SurfaceField::DefinitionName);
    act(&mut app, Action::Draft(key, "Video sampler".into()));
    act(&mut app, Action::Submit(key));
    for device in [id, copy] {
        assert_eq!(shared::header(&app, device).unwrap().name, "Video sampler");
    }
    assert_eq!(
        app.status.message(),
        None,
        "the row beside the field already says \"used by 2 Surfaces\""
    );
    assert!(!app.drafts.values.contains_key(&key), "the draft is spent");
}

#[test]
fn an_edit_to_a_definition_one_surface_uses_says_nothing_about_sharing() {
    let (mut app, id) = app();
    act(&mut app, Action::Add(id, false));
    assert!(
        app.status.message().is_none_or(|m| !m.contains("shared")),
        "{:?}",
        app.status.message()
    );
}

#[test]
fn undo_after_a_shared_edit_names_the_definition_edit() {
    let (mut app, id) = app();
    let _copy = linked(&mut app, id);
    act(&mut app, Action::Add(id, false));
    crate::gesture_steps::boundary(&mut app);
    let _ = crate::undo::update(&mut app, crate::undo::Step::Undo);
    assert_eq!(app.status.message(), Some("Undo: Edit Definition"));
    assert_eq!(surface(&app, id).unwrap().1.events().len(), 0);
}

#[test]
fn a_half_typed_definition_name_survives_choosing_another_entry() {
    let (mut app, id) = app();
    act(&mut app, Action::Add(id, false));
    act(&mut app, Action::Add(id, false));
    let keys = surface_keys(&app, id);
    select_entry(&mut app, id, keys[0].clone());
    let key = DraftKey::Surface(id, SurfaceField::DefinitionName);
    act(&mut app, Action::Draft(key, "Vid".into()));
    select_entry(&mut app, id, keys[1].clone());
    assert_eq!(app.drafts.values.get(&key).map(String::as_str), Some("Vid"));
}

#[test]
fn the_used_by_column_holds_twelve_surfaces_on_one_line() {
    // The count's word grew a letter when the device became the Control Surface (2026-12-21).
    let longest = shared::Header {
        definition: qtable_engine::model::DefinitionId(1),
        name: String::new(),
        users: 12,
    }
    .used_by();
    assert_eq!(longest, "used by 12 Surfaces");
    let face = crate::control::measure::Face::canvas(crate::style::detail::TEXT_SIZE as f32);
    let width = crate::control::measure::width(&longest, face);
    assert!(
        width <= super::view::USED_BY_WIDTH,
        "{longest:?} draws {width} wide"
    );
}

/// The editor's controls in the fixed-height frame, by the name or field each is known by.
fn editor(app: &App, id: DeviceId, control: ControlId) -> iced::Rectangle {
    let device = app.project().device(id).unwrap().1;
    let mut widget = super::super::frame::device(app, device, View::Track);
    let size = iced::Size::new(1000.0, 900.0);
    crate::control_focus::test_registry::rectangles_in(&mut widget, size)
        .into_iter()
        .find(|(held, _)| *held == control)
        .unwrap_or_else(|| panic!("no {control:?}"))
        .1
}

fn sends_at_play(app: &App, id: DeviceId) -> bool {
    surface(app, id).unwrap().1.instance.send_at_play
}

/// Send at Play stands at the editor's foot beside Delete, whatever is selected, and every row
/// of the editor keeps its height, the Definition row of a shared definition included.
#[test]
fn send_at_play_shares_the_editors_foot_with_delete_and_every_row_fits() {
    use crate::style::detail;
    let (mut app, id) = app();
    if !app.project().device(id).unwrap().1.expanded {
        act(&mut app, Action::Fold(id));
    }
    let limit =
        detail::DEVICE_TITLE_HEIGHT + detail::DEVICE_BODY_HEIGHT - f32::from(detail::PANEL_INSET);
    let action = |name| ControlId::action(View::Track, name, ControlOwner::Device(id));
    let field = |field| ControlId::field(View::Track, DraftKey::Surface(id, field));
    let foot = |app: &App, rows: &[ControlId]| {
        let switch = editor(app, id, action("surface-send-at-play"));
        let delete = editor(app, id, action("target-delete-entry"));
        assert_eq!((switch.y, switch.height), (delete.y, delete.height));
        assert!((switch.width - delete.width).abs() < 0.01, "two halves");
        assert!(switch.x + switch.width <= delete.x);
        assert_eq!(switch.height, detail::CONTROL_HEIGHT);
        assert!(switch.y + switch.height <= limit, "{switch:?}");
        let mut end = 0.0;
        for row in rows {
            let bounds = editor(app, id, *row);
            assert_eq!(bounds.height, detail::CONTROL_HEIGHT, "{row:?}");
            assert!(bounds.y >= end, "{row:?} overlaps the row above it");
            end = bounds.y + bounds.height;
        }
        assert!(end < switch.y, "the foot overlaps the row above it");
    };
    let path = field(SurfaceField::Path);
    let adds = action("target-add-parameter");
    foot(&app, &[path, adds]);
    act(&mut app, Action::Add(id, true));
    let entry = [
        path,
        adds,
        field(SurfaceField::Name),
        field(SurfaceField::EntryPath),
        action("target-send"),
    ];
    foot(&app, &entry);
    linked(&mut app, id);
    let mut shared = vec![field(SurfaceField::DefinitionName)];
    shared.extend(entry);
    foot(&app, &shared);
}

#[test]
fn a_press_on_send_at_play_turns_this_surfaces_switch_as_one_step() {
    let (mut app, id) = app();
    let twin = linked(&mut app, id);
    assert!(sends_at_play(&app, id), "a new Surface sends at Play");
    act(&mut app, Action::SendAtPlay(id, false));
    assert!(!sends_at_play(&app, id));
    assert!(sends_at_play(&app, twin), "the definition's other Surface");
    assert_eq!(app.engine.undo_label(), Some("Set Send at Play"));
    crate::edit_actions::run_edit_report(&mut app, Command::Undo, None);
    assert!(sends_at_play(&app, id));
}
