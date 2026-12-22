//! `Controls::rebuild` reuses a strip's controls only where nothing they read changed. Each case
//! edits the fixture one way; the rebuild from the unedited set's controls must equal a fresh
//! build (and the keyed oracle), and must rebuild the strips the edit reaches and no others.
use super::lookups::{by_key, project};
use super::*;
use crate::model::{DeviceId, OscAddress, Path, SendMode};

const MAIN: TrackId = TrackId(0);

/// One edit, the strips it must rebuild and the strips it must leave alone.
struct Case {
    name: &'static str,
    edit: Box<dyn Fn(&mut Project)>,
    rebuilt: &'static [u64],
    reused: &'static [u64],
}

fn case(
    name: &'static str,
    rebuilt: &'static [u64],
    reused: &'static [u64],
    edit: impl Fn(&mut Project) + 'static,
) -> Case {
    Case {
        name,
        edit: Box::new(edit),
        rebuilt,
        reused,
    }
}

fn source(controls: &Controls, track: TrackId) -> &SourceControls {
    controls
        .sources()
        .iter()
        .find(|source| source.track == track)
        .unwrap_or_else(|| panic!("no strip {track:?}"))
}

/// The fixture with track 2's Surface using track 1's definition.
fn shared() -> Project {
    let mut p = project(12);
    let definition = p
        .track(TrackId(2))
        .unwrap()
        .devices
        .iter()
        .find_map(|d| d.definition_id());
    let used = p.track(TrackId(1)).unwrap().devices[0]
        .definition_id()
        .unwrap();
    assert!(definition.is_some_and(|own| own != used));
    let surface = p
        .track_mut(TrackId(2))
        .unwrap()
        .devices
        .iter_mut()
        .find_map(|d| d.surface_mut())
        .unwrap();
    surface.definition = used;
    p.remove_unused_definitions();
    p.validate().unwrap();
    p
}

fn check(base: &Project, cases: Vec<Case>) {
    let previous = controls(base);
    assert_eq!(previous.to_vec(), by_key(base));
    for case in cases {
        let mut edited = base.clone();
        (case.edit)(&mut edited);
        edited
            .validate()
            .unwrap_or_else(|e| panic!("{}: {e}", case.name));
        let rebuilt = previous.rebuild(&edited);
        assert_eq!(
            rebuilt.to_vec(),
            controls(&edited).to_vec(),
            "{}",
            case.name
        );
        assert_eq!(rebuilt.to_vec(), by_key(&edited), "{}", case.name);
        for &track in case.rebuilt {
            assert!(
                !Arc::ptr_eq(
                    &source(&rebuilt, TrackId(track)).controls,
                    &source(&previous, TrackId(track)).controls
                ),
                "{}: strip {track} rebuilt",
                case.name
            );
        }
        for &track in case.reused {
            assert!(
                Arc::ptr_eq(
                    &source(&rebuilt, TrackId(track)).controls,
                    &source(&previous, TrackId(track)).controls
                ),
                "{}: strip {track} kept",
                case.name
            );
        }
        // And back: the edited set's controls rebuild into the unedited set's.
        assert_eq!(
            rebuilt.rebuild(base).to_vec(),
            previous.to_vec(),
            "{} undone",
            case.name
        );
    }
}

#[test]
fn a_rebuild_reuses_only_strips_whose_inputs_are_unchanged() {
    let base = project(12);
    assert_eq!(base.main.id, MAIN);
    check(
        &base,
        vec![
            case(
                "a track renamed",
                &[3],
                &[1, 2, 4, 101, 1000, 1001, 0],
                |p| {
                    p.track_mut(TrackId(3)).unwrap().name = "renamed".into();
                },
            ),
            case("a Target Path edited", &[1], &[2, 3, 4], |p| {
                p.track_mut(TrackId(1)).unwrap().devices[0]
                    .surface_mut()
                    .unwrap()
                    .path = Path::new("/elsewhere").unwrap();
            }),
            case("a Target's Device On off", &[1], &[2, 3, 4], |p| {
                p.track_mut(TrackId(1)).unwrap().devices[0].active = false;
            }),
            case("a group's path", &[1, 2, 101], &[3, 4, 1000, 1001], |p| {
                p.track_mut(TrackId(101)).unwrap().path = Path::new("/h").unwrap();
            }),
            case("a group's Activator off", &[1, 2, 101], &[3, 4], |p| {
                p.track_mut(TrackId(101)).unwrap().mixer.active = false;
            }),
            case("a receiver's path", &[1, 2, 3, 4, 1001], &[1000, 0], |p| {
                p.track_mut(TrackId(1001)).unwrap().path = Path::new("/c").unwrap();
            }),
            case(
                "a receiver's latency",
                &[1, 2, 4, 1000],
                &[3, 1001, 0],
                |p| {
                    p.track_mut(TrackId(1000)).unwrap().delay_ms = 3.0;
                },
            ),
            case("Main's delay", &[1, 2, 3, 4], &[], |p| {
                p.main.delay_ms = 4.0;
            }),
            case("a track soloed", &[1, 2, 3, 4], &[], |p| {
                p.track_mut(TrackId(3)).unwrap().mixer.solo = true;
            }),
            case("a receiver soloed", &[1, 2, 3, 4], &[], |p| {
                p.track_mut(TrackId(1000)).unwrap().mixer.solo = true;
            }),
            case("a track unrouted", &[1], &[2, 3, 4], |p| {
                p.track_mut(TrackId(1)).unwrap().route = crate::model::Route::empty();
            }),
            case(
                "two tracks swap places",
                &[],
                &[1, 2, 3, 4, 101, 1000, 1001, 0],
                |p| {
                    p.tracks.swap(3, 4);
                },
            ),
            case("a track removed", &[], &[1, 2, 4], |p| {
                p.tracks.retain(|t| t.id != TrackId(3));
                p.remove_unused_definitions();
            }),
        ],
    );
}

#[test]
fn editing_a_shared_definition_rebuilds_its_users_only() {
    let base = shared();
    check(
        &base,
        vec![
            case(
                "the shared definition's entry path",
                &[1, 2],
                &[3, 4],
                |p| {
                    p.definition_of_mut(DeviceId(1)).unwrap().parameters[1].path =
                        OscAddress::Relative("/moved".into());
                },
            ),
            case("the shared definition's Send Mode", &[1, 2], &[3, 4], |p| {
                let entry = &mut p.definition_of_mut(DeviceId(1)).unwrap().parameters[2];
                entry.send_mode = match entry.send_mode {
                    SendMode::Continuous => SendMode::EveryFrame,
                    _ => SendMode::Continuous,
                };
            }),
            case("one user's Target Path", &[2], &[1, 3, 4], |p| {
                p.track_mut(TrackId(2))
                    .unwrap()
                    .devices
                    .iter_mut()
                    .find_map(|d| d.surface_mut())
                    .unwrap()
                    .path = Path::new("/two").unwrap();
            }),
        ],
    );
}

/// While anything is soloed, what a strip sends depends on every soloed strip's way out, the
/// groups above it included. Here soloed track 1 takes its route from group 101, and receiver 1000
/// is soloed too. Re-routing the group changes no soloed strip, yet changes what tracks outside
/// the group send: the solo state must hold the soloed strips' groups.
#[test]
fn a_soloed_tracks_group_is_part_of_the_solo_state() {
    use crate::model::Route;
    let mut base = project(12);
    let one = base.track_mut(TrackId(1)).unwrap();
    one.route = Route::Group;
    one.mixer.solo = true;
    base.track_mut(TrackId(101)).unwrap().route = Route::single(TrackId(1000));
    base.track_mut(TrackId(1000)).unwrap().mixer.solo = true;
    base.validate().unwrap();
    let reroute = |p: &mut Project| {
        p.track_mut(TrackId(101)).unwrap().route = Route::single(TrackId(1001));
    };
    let mut edited = base.clone();
    reroute(&mut edited);
    let (before, after) = (controls(&base), controls(&edited));
    let outside: Vec<u64> = [3, 4]
        .into_iter()
        .filter(|&t| source(&before, TrackId(t)).controls != source(&after, TrackId(t)).controls)
        .collect();
    assert!(
        !outside.is_empty(),
        "the edit changes what a track outside the group sends"
    );
    check(
        &base,
        vec![case(
            "the soloed track's group re-routed",
            &[1, 2, 3, 4],
            &[],
            reroute,
        )],
    );
}
