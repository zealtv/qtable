//! The control rebuild finds each parameter once. `by_key` is the version it replaced, which
//! found every parameter again by its key for each recipient; it stays here as the oracle the new
//! `controls` must equal.
use super::*;
use crate::model::{
    Definitions, DeviceId, DeviceRef, EntryKey, FieldDef, FieldKey, FieldType, NewDevice,
    OscAddress, ParameterDef, Path, Route, SendMode, Track, lookup_counts,
};

/// The rebuild as it was before 2026-12-06: keys first, then a keyed lookup per use.
pub(in crate::scheduler) fn by_key(project: &Project) -> Vec<Control> {
    project
        .tracks
        .iter()
        .chain(&project.outputs)
        .chain([&project.main])
        .flat_map(|track| track.parameters(&project.definitions))
        .flat_map(|target| {
            // Recipients while the source's valve is open.
            let recipients = if project.source_sends(target.track) {
                project.parameter_recipients(&target)
            } else {
                Vec::new()
            };
            recipients.into_iter().filter_map(move |output| {
                let parameter = project.parameter(&target)?;
                Some(Control {
                    source: target.source(),
                    target: target.clone(),
                    output: output.id,
                    address: project.parameter_address(&target, output.id)?,
                    // The oracle's sets place no path variable.
                    variables: None,
                    send: send_values(&parameter)?,
                    settings: Settings {
                        mode: parameter.output.send_mode,
                        thresholds: parameter
                            .fields
                            .iter()
                            .map(|field| field.threshold)
                            .collect(),
                        delay_ms: project.send_delay_ms(target.track, output.id),
                        // The oracle's Surfaces all have Send at Play on, as a new one does.
                        send_at_play: true,
                    },
                })
            })
        })
        .collect()
}

pub(in crate::scheduler) fn add_parameters(
    track: &mut Track,
    definitions: &mut Definitions,
    device: u64,
    count: usize,
    path: &str,
) {
    let (instance, target) = track
        .first_surface_mut_or_insert(definitions, || DeviceId(device))
        .into_split();
    instance.path = Path::new(path).unwrap();
    for n in 0..count {
        let mut fields = vec![FieldDef::new(
            FieldKey("value".into()),
            FieldType::Float,
            true,
        )];
        if n % 5 == 0 {
            fields.push(FieldDef::new(
                FieldKey("steps".into()),
                FieldType::Int,
                true,
            ));
        }
        if n % 7 == 0 {
            fields.push(FieldDef::new(
                FieldKey("mode".into()),
                FieldType::String,
                true,
            ));
        }
        target.parameters.push(ParameterDef {
            key: EntryKey(format!("p{n}")),
            name: if n % 3 == 0 {
                format!("Parameter {n}")
            } else {
                String::new()
            },
            path: if n % 4 == 0 {
                OscAddress::Absolute(format!("/absolute/{n}"))
            } else {
                OscAddress::Relative(format!("/rel/{n}"))
            },
            fields,
            send_mode: if n % 2 == 0 {
                SendMode::Continuous
            } else {
                SendMode::OnRelease
            },
            description: String::new(),
            source: None,
        });
    }
    instance.values.conform(target);
}

/// Two receivers (one with latency), a group with its own path and delay, Surfaces under paths of
/// their own, a Particles device (whose parameters have no address) and a Probe.
pub(in crate::scheduler) fn project(count: usize) -> Project {
    let mut p = Project {
        outputs: vec![
            Track::new_output(TrackId(1000), "a", "127.0.0.1", 9).with_path("/a"),
            Track::new_output(TrackId(1001), "b", "127.0.0.1", 10).with_path("/b"),
        ],
        ..Project::default()
    };
    p.outputs[1].delay_ms = 7.0;
    for id in 1..=4 {
        let mut track = Track::new(TrackId(id), format!("t{id}"), 0);
        track.path = Path::new(format!("/t{id}")).unwrap();
        track.delay_ms = id as f64;
        track.route = if id == 3 {
            Route::single(TrackId(1001))
        } else {
            Route::Outputs(vec![TrackId(1000), TrackId(1001)])
        };
        add_parameters(
            &mut track,
            &mut p.definitions,
            id,
            count,
            &format!("/device{id}"),
        );
        p.tracks.push(track);
    }
    p.tracks[1].devices.insert(
        0,
        NewDevice::Particles.build(DeviceId(60), &mut Definitions::default()),
    );
    p.tracks[3] = std::mem::replace(&mut p.tracks[3], Track::new(TrackId(4), "x", 0)).with_probe();
    p.tracks[3].set_probe_on(true);
    let mut group = Track::new_group(TrackId(101), "g", p.scenes.len());
    group.path = Path::new("/g").unwrap();
    group.delay_ms = 2.0;
    p.insert_group(group, &[TrackId(1), TrackId(2)]);
    p.validate().unwrap();
    p
}

#[test]
fn controls_resolve_each_parameter_once() {
    let project = project(40);
    lookup_counts::reset();
    let controls = controls(&project).to_vec();
    assert!(controls.len() > 4 * 40, "{} controls", controls.len());
    assert_eq!(
        lookup_counts::searches(),
        0,
        "a keyed search through a Surface's parameters"
    );
    // Three Surfaces send to two receivers, one to one, but each parameter is read once.
    assert_eq!(lookup_counts::infos(), 4 * 40, "ParameterInfos built");
}

/// A case: the project, and what its controls must show, so a case can't pass by sending nothing
/// where it means to send something.
type Shows = Box<dyn Fn(&[Control])>;

fn from_track(track: u64) -> impl Fn(&Control) -> bool {
    move |control| control.target.track == TrackId(track)
}

fn from_device(track: u64, device: DeviceId) -> impl Fn(&Control) -> bool {
    move |control| {
        control.target.track == TrackId(track) && control.target.device == DeviceRef::Chain(device)
    }
}

#[test]
fn the_rebuild_returns_what_the_keyed_version_did() {
    let base = project(40);
    let probe = base.track(TrackId(4)).unwrap().devices.last().unwrap().id;
    let mut cases: Vec<(&str, Project, Shows)> = Vec::new();
    cases.push((
        "as built: a track routed to two outputs, a parameter with no address",
        base.clone(),
        Box::new(move |controls| {
            // Track 1 sends each parameter to both receivers, once each.
            let outputs = |parameter: &str| {
                controls
                    .iter()
                    .filter(|c| from_track(1)(c) && c.target.key.0 == parameter)
                    .map(|c| c.output)
                    .collect::<Vec<_>>()
            };
            assert_eq!(outputs("p1"), [TrackId(1000), TrackId(1001)]);
            // Track 3 routes to one only.
            assert!(
                controls
                    .iter()
                    .filter(|c| from_track(3)(c))
                    .all(|c| c.output == TrackId(1001))
            );
            // Particles' parameters have no address: no control, though the device has parameters.
            assert!(!controls.iter().any(from_device(2, DeviceId(60))));
            assert!(controls.iter().any(from_device(4, probe)));
        }),
    ));
    let no_address = base
        .track(TrackId(2))
        .unwrap()
        .hosts(&base.definitions)
        .filter(|(device, _)| *device == DeviceRef::Chain(DeviceId(60)))
        .flat_map(|(_, host)| host.addressed_parameters())
        .filter(|(_, piece)| piece.is_none())
        .count();
    assert!(
        no_address > 0,
        "the fixture needs parameters with no address"
    );
    let mut muted = base.clone();
    muted.track_mut(TrackId(2)).unwrap().mixer.active = false;
    cases.push((
        "a track's Activator off",
        muted,
        Box::new(|controls| {
            assert!(!controls.iter().any(from_track(2)));
            assert!(controls.iter().any(from_track(1)));
        }),
    ));
    let mut soloed = base.clone();
    soloed.track_mut(TrackId(3)).unwrap().mixer.solo = true;
    cases.push((
        "one track soloed",
        soloed,
        Box::new(|controls| {
            assert!(!controls.is_empty());
            assert!(controls.iter().all(from_track(3)));
        }),
    ));
    let mut soloed_member = base.clone();
    soloed_member.track_mut(TrackId(1)).unwrap().mixer.solo = true;
    cases.push((
        "a group's member soloed",
        soloed_member,
        Box::new(|controls| {
            assert!(controls.iter().any(from_track(1)));
            assert!(!controls.iter().any(from_track(3)));
        }),
    ));
    let mut inactive = base.clone();
    inactive.track_mut(TrackId(1)).unwrap().devices[0].active = false;
    // Device On no longer decides the controls (each send samples it at its beat), so a device
    // that is off keeps every control it had.
    cases.push((
        "a Surface's Device On off (its controls kept for the send to gate)",
        inactive,
        Box::new(|controls| {
            assert!(controls.iter().any(from_track(1)));
            assert!(controls.iter().any(from_track(2)));
        }),
    ));
    let mut probe_off = base.clone();
    probe_off.track_mut(TrackId(4)).unwrap().set_probe_on(false);
    cases.push((
        "a Probe switched off beside an active Surface (its controls kept too)",
        probe_off,
        Box::new(move |controls| {
            assert!(controls.iter().any(from_track(4)));
            assert!(controls.iter().any(from_device(4, probe)));
        }),
    ));
    let mut group_muted = base.clone();
    group_muted.track_mut(TrackId(101)).unwrap().mixer.active = false;
    cases.push((
        "the group's Activator off",
        group_muted,
        Box::new(|controls| {
            assert!(!controls.iter().any(from_track(1)));
            assert!(!controls.iter().any(from_track(2)));
            assert!(controls.iter().any(from_track(3)));
        }),
    ));
    let mut quiet_output = base.clone();
    quiet_output.outputs[0].mixer.active = false;
    cases.push((
        "one receiver off",
        quiet_output,
        Box::new(|controls| {
            assert!(controls.iter().all(|c| c.output == TrackId(1001)));
            assert!(controls.iter().any(from_track(1)));
        }),
    ));
    let mut unrouted = base.clone();
    unrouted.track_mut(TrackId(1)).unwrap().route = Route::empty();
    cases.push((
        "one track unrouted",
        unrouted,
        Box::new(|controls| assert!(!controls.iter().any(from_track(1)))),
    ));
    let mut to_self = base.clone();
    to_self.outputs[1]
        .devices
        .push(NewDevice::Surface.build(DeviceId(90), &mut to_self.definitions));
    add_parameters(
        &mut to_self.outputs[1],
        &mut to_self.definitions,
        90,
        6,
        "/self",
    );
    cases.push((
        "a Surface on a receiver",
        to_self,
        Box::new(|controls| assert!(controls.iter().any(from_track(1001)))),
    ));
    let mut main = base;
    main.main = Track::new_output(TrackId(0), "main", "127.0.0.1", 11).with_path("/main");
    main.main
        .devices
        .push(NewDevice::Surface.build(DeviceId(91), &mut main.definitions));
    add_parameters(&mut main.main, &mut main.definitions, 91, 6, "/m");
    cases.push((
        "a Surface on Main",
        main,
        Box::new(|controls| assert!(controls.iter().any(from_track(0)))),
    ));
    for (name, project, shows) in cases {
        let old = by_key(&project);
        let new = controls(&project).to_vec();
        assert_eq!(new, old, "{name}");
        shows(&new);
    }
}
