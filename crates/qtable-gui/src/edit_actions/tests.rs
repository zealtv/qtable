use super::*;
use crate::drafts::TrackField;
use crate::status::Severity;
use qtable_engine::engine::Engine;
use qtable_engine::model::{FieldType, OscArgument};

fn app() -> App {
    App::new(
        Engine::new(crate::files::new_project()).unwrap(),
        "120".into(),
        None,
    )
}

#[test]
fn rejected_manual_events_do_not_flash() {
    use qtable_engine::model::{DeviceId, EntryKey, EventRef};
    let mut app = app();
    let track = app.project().tracks[0].id;
    let event = EventRef {
        device: DeviceId(u64::MAX),
        key: EntryKey("missing".into()),
    };
    execute(
        &mut app,
        Command::FireEvent {
            track,
            event: event.clone(),
        },
    );
    assert!(app.status.message().is_some());
    assert!(
        !app.event_feedback
            .lit(track, &event, std::time::Instant::now())
    );
}

#[test]
fn rejected_field_keeps_its_draft_and_snapshot_then_success_clears_only_that_field() {
    let mut app = app();
    let track = app.project().tracks[0].id;
    let key = DraftKey::Track(track, TrackField::Path);
    let other = DraftKey::Track(track, TrackField::Name);
    app.drafts.values.insert(key, "/bad path".into());
    app.drafts.values.insert(other, "unfinished name".into());
    let revision = app.project_revision();
    let before = app.project().clone();
    app.snapshot.tempo_bpm = -1.0;
    assert!(
        run_edit_report(
            &mut app,
            Command::Edit(ProjectEdit::SetTrackPath {
                track,
                path: "/bad path".into(),
            }),
            Some(key),
        )
        .is_none()
    );
    assert_eq!(app.project_revision(), revision);
    assert_eq!(app.project(), &before);
    assert_eq!(app.snapshot.tempo_bpm, -1.0);
    assert_eq!(app.drafts.values[&key], "/bad path");
    assert_eq!(app.status.message(), Some(app.drafts.errors[&key].as_str()));
    assert_eq!(app.status.severity(), Severity::Error);

    assert!(
        run_edit_report(
            &mut app,
            Command::Edit(ProjectEdit::SetTrackPath {
                track,
                path: "/fixed".into(),
            }),
            Some(key),
        )
        .is_some()
    );
    assert_eq!(app.snapshot.tempo_bpm, app.project().tempo.bpm());
    assert!(!app.drafts.values.contains_key(&key));
    assert!(!app.drafts.errors.contains_key(&key));
    assert_eq!(app.drafts.values[&other], "unfinished name");
    assert!(app.status.message().is_none());
}

#[test]
fn unkeyed_edit_keeps_drafts_and_returns_conversion_details_with_a_notice() {
    let project = qtable_engine::file::load(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/hit-arguments.ron"
    ))
    .unwrap();
    let mut app = App::new(Engine::new(project).unwrap(), "120".into(), None);
    let track = &app.project().tracks[0];
    let device = track.devices[0].id;
    let target = track.devices[0]
        .surface_view(&app.project().definitions)
        .unwrap();
    let entry = target.events()[0].key.clone();
    let field = target.events()[0].fields[0].key.clone();
    let key = DraftKey::Track(track.id, TrackField::Name);
    app.drafts.values.insert(key, "unfinished".into());
    app.drafts.errors.insert(key, "previous rejection".into());
    app.status.show_error("old error");
    let edit = ProjectEdit::edit_definition_of(
        app.project(),
        device,
        qtable_engine::edit::DefinitionEdit::SetFieldType {
            entry,
            field,
            value_type: FieldType::Float,
        },
    )
    .unwrap();
    let report = run_edit_report(&mut app, Command::Edit(edit), None).unwrap();
    assert_eq!(report.converted_hits, 1);
    assert_eq!(report.signature.as_ref().unwrap()[0], FieldType::Float);
    assert_eq!(
        app.project().tracks[0].slots[0]
            .clip
            .as_ref()
            .unwrap()
            .events[0]
            .arguments[0],
        OscArgument::Float(0.0)
    );
    assert!(
        app.status
            .message()
            .unwrap()
            .starts_with("Converted 1 hit to ")
    );
    assert_eq!(app.status.severity(), Severity::Notice);
    assert_eq!(app.drafts.values[&key], "unfinished");
    assert_eq!(app.drafts.errors[&key], "previous rejection");
}

#[test]
fn a_shared_definition_edit_adds_its_reach_to_what_it_converted() {
    let mut app = app();
    let report = |hits, users| EditReport {
        converted_hits: hits,
        shared_definition_users: users,
        ..EditReport::default()
    };
    notify_conversions(&mut app, &report(0, 1), true);
    assert_eq!(app.status.message(), None, "a sole user is not sharing");
    notify_conversions(&mut app, &report(2, 3), true);
    assert_eq!(
        app.status.message(),
        Some("Converted 2 hits; Edited the definition shared by 3 Surfaces")
    );
    notify_conversions(&mut app, &report(2, 1), true);
    assert_eq!(app.status.message(), Some("Converted 2 hits"));
    notify_conversions(&mut app, &report(0, 2), true);
    assert_eq!(
        app.status.message(),
        Some("Edited the definition shared by 2 Surfaces")
    );
}

#[test]
fn lanes_joined_with_something_lost_say_what() {
    let report = EditReport {
        converted_points: 12,
        joined_loops: 1,
        joined_held: 2,
        ..EditReport::default()
    };
    assert_eq!(
        conversions_text(&report, false).as_deref(),
        Some(
            "Converted 12 envelope points; 1 lane with its own loop joined as one pass plays it; \
             2 arguments with no lane joined at their Surfaces' values"
        )
    );
}

#[test]
fn a_row_write_says_how_many_smooth_points_became_corners() {
    let said = |cornered_points, removed_points| {
        let report = EditReport {
            cornered_points,
            removed_points,
            ..EditReport::default()
        };
        conversions_text(&report, false)
    };
    assert_eq!(said(0, 0), None);
    assert_eq!(
        said(1, 0).as_deref(),
        Some("1 Smooth point became a corner")
    );
    let said = said(4, 1).unwrap();
    assert!(said.ends_with("; 4 Smooth points became corners"), "{said}");
}

#[test]
fn a_removal_says_the_lanes_and_the_modulations_that_went_with_it() {
    let mut app = app();
    let mut said = |removed_lanes, removed_modulations| {
        let report = EditReport {
            removed_lanes,
            removed_in_clips: removed_lanes.min(1),
            removed_modulations,
            ..EditReport::default()
        };
        notify_removal(&mut app, &report, "Dimmer");
        app.status.message().unwrap().to_owned()
    };
    assert_eq!(said(0, 0), "Removed Dimmer");
    assert_eq!(said(2, 0), "Removed Dimmer and 2 lanes in 1 clip");
    assert_eq!(said(0, 1), "Removed Dimmer and 1 modulation");
    assert_eq!(
        said(1, 2),
        "Removed Dimmer, 1 lane in 1 clip and 2 modulations"
    );
}

#[test]
fn double_speed_says_what_it_rounded() {
    let said = |rounded_hits, rounded_points| {
        let report = EditReport {
            rounded_hits,
            rounded_points,
            ..EditReport::default()
        };
        conversions_text(&report, false)
    };
    assert_eq!(said(0, 0), None);
    assert_eq!(
        said(1, 0).as_deref(),
        Some("Moved 1 hit half a tick earlier, to a whole tick")
    );
    assert_eq!(
        said(2, 1).as_deref(),
        Some("Moved 2 hits and 1 envelope point half a tick earlier, to whole ticks")
    );
    assert_eq!(
        said(0, 3).as_deref(),
        Some("Moved 3 envelope points half a tick earlier, to whole ticks")
    );
}

#[test]
fn a_row_write_says_how_many_fades_of_a_colour_became_wheel_fades() {
    let said = |wheel_fades| {
        let report = EditReport {
            wheel_fades,
            ..EditReport::default()
        };
        conversions_text(&report, false)
    };
    assert_eq!(said(0), None);
    assert_eq!(said(1).as_deref(), Some("1 fade became a Wheel fade"));
    assert_eq!(said(3).as_deref(), Some("3 fades became Wheel fades"));
}
