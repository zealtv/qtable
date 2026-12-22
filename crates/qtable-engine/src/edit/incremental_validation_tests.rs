//! Validate each definition once, and after an edit only what it changed (decided
//! 2026-12-06). `Project::take_stored_checks` counts the tracks and definitions a stored
//! validation walked.
use super::*;
use crate::model::{DefinitionId, StoredChecks};

fn project_with_surfaces(count: u64) -> Project {
    let mut p = Project {
        scenes: (1..=3)
            .map(|id| crate::model::Scene {
                id: SceneId(id),
                name: format!("S{id}"),
                follow_actions: crate::model::SceneFollowActions::default(),
                tempo: None,
                time_signature: None,
            })
            .collect(),
        tracks: (1..=count)
            .map(|id| Track::new(TrackId(id), format!("T{id}"), 3))
            .collect(),
        ..Project::default()
    };
    for id in 1..=count {
        apply(
            &mut p,
            ProjectEdit::AddDevice {
                track: TrackId(id),
                kind: crate::model::NewDevice::Surface,
                at: None,
            },
        )
        .unwrap();
    }
    p
}

fn device_on(p: &Project, track: u64) -> crate::model::DeviceId {
    p.track(TrackId(track)).unwrap().devices[0].id
}

fn definition_of(p: &Project, track: u64) -> DefinitionId {
    p.track(TrackId(track)).unwrap().devices[0]
        .definition_id()
        .unwrap()
}

/// Point track `from`'s Surface at track `onto`'s definition, as a hand-written set can: two
/// Surfaces that share one definition. The definition it had is no longer used.
fn share(p: &mut Project, from: u64, onto: u64) {
    let shared = definition_of(p, onto);
    let device = device_on(p, from);
    p.tracks
        .iter_mut()
        .find(|t| t.id == TrackId(from))
        .unwrap()
        .devices
        .iter_mut()
        .find(|d| d.id == device)
        .unwrap()
        .kind
        .surface_mut()
        .unwrap()
        .definition = shared;
    p.remove_unused_definitions();
}

fn add_parameter(p: &mut Project, track: u64) {
    let device = device_on(p, track);
    let add = crate::edit::DefinitionEdit::AddParameter {
        path: crate::model::OscAddress::Relative("/gain".into()),
        name: "Gain".into(),
    };
    let add = ProjectEdit::edit_definition_of(p, device, add).unwrap();
    apply(p, add).unwrap();
}

fn rename(p: &mut Project, track: u64) {
    apply(
        p,
        ProjectEdit::RenameTrack {
            track: TrackId(track),
            name: "Renamed".into(),
        },
    )
    .unwrap();
}

#[test]
fn a_rename_validates_only_the_renamed_track() {
    let mut p = project_with_surfaces(4);
    Project::take_stored_checks();
    rename(&mut p, 2);
    assert_eq!(
        Project::take_stored_checks(),
        StoredChecks {
            tracks: 1,
            definitions: 0
        }
    );
    assert_eq!(p.track(TrackId(2)).unwrap().name, "Renamed");
}

#[test]
fn full_validation_checks_each_track_and_each_shared_definition_once() {
    let mut p = project_with_surfaces(4);
    share(&mut p, 2, 1);
    share(&mut p, 3, 1);
    assert_eq!(p.definitions.iter().count(), 2);
    Project::take_stored_checks();
    p.validate_stored().unwrap();
    // Four tracks, plus Main (a strip with a chain slot of its own); two definitions, though
    // three Surfaces use one of them.
    assert_eq!(
        Project::take_stored_checks(),
        StoredChecks {
            tracks: 5,
            definitions: 2
        }
    );
}

#[test]
fn editing_a_shared_definition_validates_it_once_and_its_users_only() {
    let mut p = project_with_surfaces(4);
    share(&mut p, 2, 1);
    share(&mut p, 3, 1);
    Project::take_stored_checks();
    add_parameter(&mut p, 1);
    // Tracks 1 to 3 use the changed definition; track 4 and Main don't.
    assert_eq!(
        Project::take_stored_checks(),
        StoredChecks {
            tracks: 3,
            definitions: 1
        }
    );
}

#[test]
fn a_value_edit_of_one_track_validates_no_definition() {
    let mut p = project_with_surfaces(3);
    add_parameter(&mut p, 2);
    let device = device_on(&p, 2);
    Project::take_stored_checks();
    apply(
        &mut p,
        ProjectEdit::EditSurface {
            device,
            edit: crate::edit::SurfaceEdit::SetPath("/strings".into()),
        },
    )
    .unwrap();
    assert_eq!(
        Project::take_stored_checks(),
        StoredChecks {
            tracks: 1,
            definitions: 0
        }
    );
}

#[test]
fn a_raw_whole_project_check_still_walks_everything() {
    let p = project_with_surfaces(4);
    Project::take_stored_checks();
    p.validate_stored().unwrap();
    assert_eq!(
        Project::take_stored_checks(),
        StoredChecks {
            tracks: 5,
            definitions: 4
        }
    );
}

/// The delta check must refuse what the full check refuses, even where the track that breaks
/// is one the edit never touched.
fn assert_since_agrees(previous: &Project, candidate: &Project, refused: bool) {
    previous.validate_stored().unwrap();
    assert_eq!(candidate.validate_stored().is_err(), refused, "full check");
    assert_eq!(
        candidate.validate_stored_since(previous).is_err(),
        refused,
        "delta check"
    );
}

#[test]
fn a_definition_change_that_breaks_an_untouched_tracks_clip_is_refused() {
    use crate::model::*;
    let mut p = project_with_surfaces(2);
    let device = device_on(&p, 1);
    let add = crate::edit::DefinitionEdit::AddEvent {
        path: OscAddress::Relative("/note".into()),
        name: "Note".into(),
    };
    let add = ProjectEdit::edit_definition_of(&p, device, add).unwrap();
    apply(&mut p, add).unwrap();
    share(&mut p, 2, 1);
    let go = OscAddress::Relative("/note".into());
    let event = p.hit(TrackId(2), BeatTime(960), go, Vec::new()).unwrap();
    apply(
        &mut p,
        ProjectEdit::CreateClip {
            track: TrackId(2),
            slot: 0,
            length: BeatTime(3840),
        },
    )
    .unwrap();
    apply(
        &mut p,
        ProjectEdit::AddEvent {
            track: TrackId(2),
            slot: 0,
            event,
            carried: None,
        },
    )
    .unwrap();
    p.validate_stored().unwrap();

    // Track 2 stays the very same `Arc`; only the shared definition changes, and track 1's
    // Surface is the only handle on it that moves with it.
    let mut broken = p.clone();
    let id = definition_of(&broken, 1);
    broken.definitions.get_mut(id).unwrap().events.clear();
    assert!(
        broken
            .track(TrackId(2))
            .unwrap()
            .ptr_eq(p.track(TrackId(2)).unwrap())
    );
    assert_since_agrees(&p, &broken, true);
}

#[test]
fn a_group_delay_that_pushes_an_untouched_member_out_of_bounds_is_refused() {
    let mut p = project_with_surfaces(2);
    apply(
        &mut p,
        ProjectEdit::CreateGroup {
            tracks: vec![TrackId(1), TrackId(2)],
        },
    )
    .unwrap();
    p.tracks
        .iter_mut()
        .find(|t| t.id == TrackId(1))
        .unwrap()
        .delay_ms = 600.0;
    p.validate_stored().unwrap();
    let group = p.group_tracks().next().unwrap().id;
    let mut broken = p.clone();
    broken
        .tracks
        .iter_mut()
        .find(|t| t.id == group)
        .unwrap()
        .delay_ms = 600.0;
    assert!(
        broken
            .track(TrackId(1))
            .unwrap()
            .ptr_eq(p.track(TrackId(1)).unwrap())
    );
    assert_since_agrees(&p, &broken, true);
}

#[test]
fn an_unchanged_project_is_accepted_without_walking_any_track() {
    let p = project_with_surfaces(3);
    Project::take_stored_checks();
    p.clone().validate_stored_since(&p).unwrap();
    assert_eq!(Project::take_stored_checks(), StoredChecks::default());
}

/// Two tracks with Surfaces, both routed to one output; track 1 carries 600 ms of delay.
fn routed_project() -> (Project, TrackId) {
    let mut p = project_with_surfaces(2);
    apply(
        &mut p,
        ProjectEdit::AddOutput {
            name: "Out".into(),
            host: "127.0.0.1".into(),
            port: 9000,
        },
    )
    .unwrap();
    let output = p.outputs[0].id;
    apply(
        &mut p,
        ProjectEdit::SetTrackRoutes {
            routes: vec![
                (TrackId(1), crate::model::Route::single(output)),
                (TrackId(2), crate::model::Route::single(output)),
            ],
        },
    )
    .unwrap();
    p.tracks
        .iter_mut()
        .find(|t| t.id == TrackId(1))
        .unwrap()
        .delay_ms = 600.0;
    p.validate_stored().unwrap();
    (p, output)
}

#[test]
fn an_output_latency_that_pushes_an_untouched_track_out_of_bounds_is_refused() {
    let (p, output) = routed_project();
    let mut broken = p.clone();
    broken
        .outputs
        .iter_mut()
        .find(|o| o.id == output)
        .unwrap()
        .delay_ms = 600.0;
    assert!(
        broken
            .track(TrackId(1))
            .unwrap()
            .ptr_eq(p.track(TrackId(1)).unwrap())
    );
    assert_since_agrees(&p, &broken, true);
}

#[test]
fn a_main_delay_that_pushes_an_untouched_track_out_of_bounds_is_refused() {
    let (p, _) = routed_project();
    let mut broken = p.clone();
    broken.main.delay_ms = 600.0;
    assert!(
        broken
            .track(TrackId(1))
            .unwrap()
            .ptr_eq(p.track(TrackId(1)).unwrap())
    );
    assert_since_agrees(&p, &broken, true);
}

#[test]
fn a_scene_that_goes_from_under_untouched_tracks_is_refused() {
    let p = project_with_surfaces(2);
    let mut broken = p.clone();
    broken.scenes.pop();
    assert!(
        broken
            .track(TrackId(1))
            .unwrap()
            .ptr_eq(p.track(TrackId(1)).unwrap())
    );
    assert_since_agrees(&p, &broken, true);
}

#[test]
fn an_output_that_goes_while_an_untouched_track_routes_to_it_is_refused() {
    let (p, _) = routed_project();
    let mut broken = p.clone();
    broken.outputs.clear();
    assert!(
        broken
            .track(TrackId(1))
            .unwrap()
            .ptr_eq(p.track(TrackId(1)).unwrap())
    );
    assert_since_agrees(&p, &broken, true);
}

#[test]
fn the_stored_check_reads_each_parameter_once_without_a_keyed_search() {
    use crate::model::lookup_counts;
    let mut p = project_with_surfaces(3);
    for _ in 0..4 {
        add_parameter(&mut p, 1);
    }
    share(&mut p, 2, 1);
    p.validate_stored().unwrap();
    lookup_counts::reset();
    p.validate_stored().unwrap();
    // Two users of the four-parameter definition and one of the empty one: one `ParameterInfo`
    // per parameter per user, and no search by key. Three keyed reads per parameter made a
    // shared definition's edit cost a whole-set check (2026-12-08).
    assert_eq!(lookup_counts::searches(), 0, "keyed searches");
    assert_eq!(lookup_counts::infos(), 2 * 4, "ParameterInfos built");
}

/// Whether `track` is still the very `Arc` `before` holds.
fn still_shared(p: &Project, before: &Project, track: TrackId) -> bool {
    p.track(track).unwrap().ptr_eq(before.track(track).unwrap())
}

/// `routed_project` with a second output that no track routes to.
fn two_outputs() -> (Project, TrackId, TrackId) {
    let (mut p, first) = routed_project();
    apply(
        &mut p,
        ProjectEdit::AddOutput {
            name: "Second".into(),
            host: "127.0.0.1".into(),
            port: 9001,
        },
    )
    .unwrap();
    let second = p.outputs[1].id;
    (p, first, second)
}

// An edit reads through `&Track` and takes `&mut` only on the tracks it changes: assigning
// through a shared track copies it even when the value is already there, and a copy no longer
// shares with the undo step, skips validation or keeps its controls (2026-12-08: a plain Solo
// click copied every track).

#[test]
fn an_exclusive_solo_leaves_the_strips_it_does_not_change_shared() {
    let (p, first, second) = two_outputs();
    let mut after = p.clone();
    apply(
        &mut after,
        ProjectEdit::SetSolo {
            strips: vec![TrackId(1)],
            solo: true,
            exclusive: true,
        },
    )
    .unwrap();
    assert!(after.track(TrackId(1)).unwrap().mixer.solo);
    for strip in [TrackId(2), first, second] {
        assert!(still_shared(&after, &p, strip), "{strip:?}");
    }
}

#[test]
fn an_exclusive_output_solo_leaves_the_strips_it_does_not_change_shared() {
    let (p, first, second) = two_outputs();
    let mut after = p.clone();
    apply(
        &mut after,
        ProjectEdit::SetOutputSolo {
            output: second,
            solo: true,
            exclusive: true,
        },
    )
    .unwrap();
    for strip in [TrackId(1), TrackId(2), first] {
        assert!(still_shared(&after, &p, strip), "{strip:?}");
    }
}

#[test]
fn removing_an_output_leaves_the_tracks_that_do_not_route_to_it_shared() {
    let (p, _, second) = two_outputs();
    let mut after = p.clone();
    apply(
        &mut after,
        ProjectEdit::RemoveTracks {
            tracks: vec![second],
        },
    )
    .unwrap();
    assert_eq!(after.outputs.len(), 1);
    for track in [TrackId(1), TrackId(2)] {
        assert!(still_shared(&after, &p, track), "{track:?}");
    }
}

#[test]
fn particles_settings_leave_the_tracks_that_do_not_automate_the_device_shared() {
    let mut p = project_with_surfaces(3);
    apply(
        &mut p,
        ProjectEdit::AddDevice {
            track: TrackId(3),
            kind: crate::model::NewDevice::Particles,
            at: None,
        },
    )
    .unwrap();
    let mut device = p.track(TrackId(3)).unwrap().devices.iter();
    let device = device.find(|d| d.particles().is_some()).unwrap().clone();
    let settings = device.particles().unwrap().settings.clone();
    let mut after = p.clone();
    apply(
        &mut after,
        ProjectEdit::SetParticles {
            device: device.id,
            settings,
        },
    )
    .unwrap();
    for track in [TrackId(1), TrackId(2)] {
        assert!(still_shared(&after, &p, track), "{track:?}");
    }
}
