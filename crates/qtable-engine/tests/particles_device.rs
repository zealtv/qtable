//! The Particles device as a stored kind: its fixture (format 16), that older sets load
//! unchanged, its edit and undo, the frame form's byte arithmetic against a real OSC encoder, and
//! the limits it shares with the generator contract.
use qtable_engine::edit::ProjectEdit;
use qtable_engine::engine::{Command, Engine};
use qtable_engine::file;
use qtable_engine::generator::{MAX_ARGS, MAX_MESSAGES};
use qtable_engine::model::*;
use rosc::{OscMessage, OscPacket, OscType};
use std::fs;
use std::path::PathBuf;

fn manifest() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn fixture() -> PathBuf {
    manifest().join("tests/fixtures/v16-particles.ron")
}

fn scratch(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "qtable-particles-{name}-{}.ron",
        std::process::id()
    ))
}

/// The fixture's Particles device and the track that holds it.
fn particles_of(project: &Project) -> (&Track, &Device, &ParticlesDevice) {
    project
        .tracks
        .iter()
        .find_map(|track| {
            track.devices.iter().find_map(|device| match &device.kind {
                DeviceKind::Particles(particles) => Some((track, device, particles.as_ref())),
                _ => None,
            })
        })
        .expect("the fixture holds a Particles device")
}

// ---- The stored shape. ----

#[test]
fn the_fixture_stores_every_setting_and_value_the_device_has() {
    let project = file::load(fixture()).unwrap();
    project.validate().unwrap();
    let (track, device, particles) = particles_of(&project);
    assert_eq!(device.name, "Blobs");
    // A Generator stands ahead of the Target in the chain.
    assert_eq!(
        track
            .devices
            .iter()
            .map(|d| d.kind.capabilities().category)
            .collect::<Vec<_>>(),
        [DeviceCategory::Generator, DeviceCategory::Target]
    );
    let settings = &particles.settings;
    assert_eq!((settings.seed, settings.id_offset), (7, 100));
    assert_eq!(settings.units, "px");
    assert_eq!(settings.bounds.x_max, 1920.0);
    assert_eq!(settings.form, ParticleForm::Frame);
    assert_eq!(
        settings.update.address,
        OscAddress::Relative("/blob/update".into())
    );
    assert_eq!(
        settings.update.signature(),
        [
            FieldType::Int,
            FieldType::String,
            FieldType::Float,
            FieldType::Float,
            FieldType::Float,
            FieldType::Float,
            FieldType::Bool,
        ]
    );
    let start = settings.start.as_ref().expect("Start is on");
    assert_eq!(start.address, OscAddress::Absolute("/blob/start".into()));
    assert!(
        start
            .arguments
            .contains(&TemplateArgument::Constant(OscArgument::String(
                "hello".into()
            )))
    );
    assert!(settings.end.is_some());
    assert_eq!(particles.values.points(), 5);
    assert_eq!(particles.values.motion_mode(), ParticleMotion::Orbit);
    assert_eq!(particles.values.edge_mode(), ParticleEdges::Wrap);
    assert_eq!(particles.values.rate, 30.0);
    // Positions and lengths are stored in the device's own units (here pixels).
    let values = &particles.values;
    assert_eq!((values.centre_x, values.centre_y), (960.0, 540.0));
    assert_eq!(
        (values.size, values.orbit_radius, values.spread),
        (48.0, 400.0, 300.0)
    );
    for parameter in ParticleParameter::ALL {
        let spec = parameter.spec(&settings.bounds);
        assert_eq!(
            spec.check(values.get(*parameter)),
            Ok(values.get(*parameter))
        );
    }
    // Its lanes name its parameters by key, which is how an envelope reaches a parameter.
    let clip = track.slots[0].clip.as_ref().unwrap();
    let keys: Vec<_> = clip
        .lanes
        .iter()
        .filter_map(Lane::envelope)
        .filter(|e| e.target.device == DeviceRef::Chain(device.id))
        .map(|e| e.target.parameter.0.as_str())
        .collect();
    assert_eq!(keys, ["rate", "clear"]);
    // And the stream it declares follows the templates, in index order.
    let decl = device.kind.stream().unwrap();
    assert_eq!(decl.seed, 7);
    assert_eq!(
        decl.outputs
            .iter()
            .map(|o| o.key.as_ref())
            .collect::<Vec<_>>(),
        ["update", "start", "end"]
    );
}

#[test]
fn the_fixture_is_what_the_writer_saves_and_a_second_save_repeats_it() {
    let project = file::load(fixture()).unwrap();
    let path = scratch("resave");
    file::save(&path, &project).unwrap();
    let saved = fs::read_to_string(&path).unwrap();
    assert_eq!(saved, fs::read_to_string(fixture()).unwrap());
    assert!(saved.contains("version: 16") && saved.contains("Particles(("));
    assert_eq!(file::load(&path).unwrap(), project);
    fs::remove_file(path).unwrap();
}

#[test]
fn a_settings_field_the_build_does_not_know_is_refused_at_every_depth() {
    let text = fs::read_to_string(fixture()).unwrap();
    for anchor in [
        "settings: (",
        "bounds: (",
        "update: (",
        "values: (",
        "Point(\n",
    ] {
        let at = text
            .find(anchor)
            .unwrap_or_else(|| panic!("{anchor} in the fixture"))
            + anchor.len();
        let planted = format!("{}zz_unknown: 1,{}", &text[..at], &text[at..]);
        let path = scratch("unknown");
        fs::write(&path, planted).unwrap();
        let loaded = file::load(&path);
        fs::remove_file(&path).unwrap();
        assert!(loaded.is_err(), "an unknown field after {anchor:?} loaded");
    }
}

#[test]
fn a_device_missing_from_an_older_writer_reads_with_the_defaults() {
    // A hand-written device with only what differs; the rest takes the defaults.
    let text = fs::read_to_string(fixture()).unwrap();
    let start = text.find("kind: Particles((").unwrap();
    let end = text[start..].find("                        )),\n").unwrap() + start;
    let short = format!(
        "{}kind: Particles((values: (count: 9.0))),\n{}",
        &text[..start],
        &text[end + "                        )),\n".len()..]
    );
    let path = scratch("short");
    fs::write(&path, short).unwrap();
    let project = file::load(&path);
    fs::remove_file(&path).unwrap();
    let project = project.unwrap();
    let (_, _, particles) = particles_of(&project);
    assert_eq!(particles.values.points(), 9);
    assert_eq!(particles.settings, ParticlesSettings::default());
}

// ---- Older sets load unchanged. ----

#[test]
fn every_example_and_older_fixture_loads_as_format_15_exactly_as_it_does_as_16() {
    let mut checked = 0;
    for root in [
        manifest().join("../../examples"),
        manifest().join("tests/fixtures"),
    ] {
        for entry in fs::read_dir(root).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_none_or(|e| e != "ron") {
                continue;
            }
            let text = fs::read_to_string(&path).unwrap();
            // Format 15 has no Particles device, so a set holding one has no format-15 form.
            if !text.contains("version: 16,") || text.contains("Particles((") {
                continue;
            }
            // The same set, as a format-15 writer would have stamped it.
            let older = text.replacen("version: 16,", "version: 15,", 1);
            let (old_path, new_path) = (scratch("older"), scratch("newer"));
            fs::write(&old_path, older).unwrap();
            fs::write(&new_path, &text).unwrap();
            let (old, new) = (
                file::load(&old_path).unwrap(),
                file::load(&new_path).unwrap(),
            );
            fs::remove_file(old_path).unwrap();
            fs::remove_file(new_path).unwrap();
            assert_eq!(old, new, "{}", path.display());
            checked += 1;
        }
    }
    assert!(checked >= 4, "the four examples at least: {checked}");
}

#[test]
fn the_frozen_format_15_fixture_still_loads_and_saves_as_16() {
    let path = manifest().join("tests/fixtures/v15-regions.ron");
    assert!(fs::read_to_string(&path).unwrap().contains("version: 15,"));
    let project = file::load(&path).unwrap();
    let out = scratch("v15");
    file::save(&out, &project).unwrap();
    let saved = fs::read_to_string(&out).unwrap();
    fs::remove_file(out).unwrap();
    assert!(saved.contains("version: 16,") && !saved.contains("Particles"));
}

#[test]
fn a_build_refuses_a_format_it_does_not_know_with_its_own_number() {
    let text = fs::read_to_string(fixture())
        .unwrap()
        .replacen("version: 16,", "version: 17,", 1);
    let path = scratch("future");
    fs::write(&path, text).unwrap();
    let error = file::load(&path).unwrap_err().to_string();
    fs::remove_file(path).unwrap();
    assert!(
        error.contains("version 17") && error.contains("supports version 16"),
        "{error}"
    );
}

// ---- The edit and its undo. ----

fn engine() -> (Engine, DeviceId, DeviceId) {
    let project = file::load(fixture()).unwrap();
    let (_, particles, _) = particles_of(&project);
    let target = project
        .tracks
        .iter()
        .find_map(|t| t.targets().next())
        .unwrap()
        .0
        .id;
    let particles = particles.id;
    (Engine::new(project).unwrap(), particles, target)
}

#[test]
fn set_particles_replaces_the_settings_and_leaves_the_values_and_undo_restores_them() {
    let (mut engine, device, _) = engine();
    let before = engine.project().clone();
    let mut settings = particles_of(&before).2.settings.clone();
    settings.seed = 99;
    settings.id_offset = 500;
    settings.form = ParticleForm::PerPoint;
    settings.end = None;
    engine
        .execute(Command::Edit(ProjectEdit::SetParticles {
            device,
            settings: settings.clone(),
        }))
        .unwrap();
    let after = particles_of(engine.project()).2.clone();
    assert_eq!(after.settings, settings);
    assert_eq!(after.values, particles_of(&before).2.values);
    assert_eq!(after.stream().outputs.len(), 2, "End is off");
    engine.execute(Command::Undo).unwrap();
    assert_eq!(engine.project(), &before);
    engine.execute(Command::Redo).unwrap();
    assert_eq!(particles_of(engine.project()).2.settings, settings);
}

#[test]
fn new_bounds_bring_the_values_and_the_envelope_points_inside_their_ranges_and_undo_restores_them()
{
    let mut project = file::load(fixture()).unwrap();
    let (track_id, device) = {
        let (track, device, _) = particles_of(&project);
        (track.id, device.id)
    };
    let size_lane = Lane::Envelope(AutomationEnvelope {
        region: None,
        target: ArgumentRef {
            device: DeviceRef::Chain(device),
            parameter: ParameterKey("size".into()),
            field: FieldKey("value".into()),
        },
        points: [(0, 20.0), (240, 400.0)]
            .into_iter()
            .map(|(time, value)| Breakpoint {
                time: BeatTime(time),
                value,
                curve: 0.0,
            })
            .collect(),
    });
    project.track_mut(track_id).unwrap().slots[0]
        .clip
        .as_mut()
        .unwrap()
        .lanes
        .push(size_lane);
    project.validate().unwrap();
    let mut engine = Engine::new(project).unwrap();
    let before = engine.project().clone();
    let mut settings = particles_of(&before).2.settings.clone();
    settings.bounds = ParticleBounds {
        x_min: 0.0,
        x_max: 100.0,
        y_min: 0.0,
        y_max: 50.0,
    };
    engine
        .execute(Command::Edit(ProjectEdit::SetParticles {
            device,
            settings,
        }))
        .unwrap();
    let after = engine.project();
    after.validate().unwrap();
    let values = &particles_of(after).2.values;
    // The pixel values 960, 540, 48 and 400 do not fit 100 by 50: each lands on its range's end.
    assert_eq!((values.centre_x, values.centre_y), (100.0, 50.0));
    assert_eq!(
        (values.size, values.orbit_radius, values.spread),
        (48.0, 100.0, 100.0)
    );
    assert_eq!(values.rate, 30.0, "a rate does not follow the bounds");
    let lane = after.track(track_id).unwrap().slots[0]
        .clip
        .as_ref()
        .unwrap()
        .lanes
        .iter()
        .filter_map(Lane::envelope)
        .find(|e| e.target.parameter.0 == "size")
        .unwrap();
    assert_eq!(
        lane.points.iter().map(|p| p.value).collect::<Vec<_>>(),
        [20.0, 100.0]
    );
    engine.execute(Command::Undo).unwrap();
    assert_eq!(engine.project(), &before);
}

#[test]
fn a_device_with_start_and_end_off_saves_and_loads_as_it_was() {
    let mut project = file::load(fixture()).unwrap();
    let device = particles_of(&project).1.id;
    let DeviceKind::Particles(particles) = &mut project.device_mut(device).unwrap().kind else {
        unreachable!()
    };
    particles.settings.start = None;
    particles.settings.end = None;
    project.validate().unwrap();
    let path = scratch("off");
    file::save(&path, &project).unwrap();
    let loaded = file::load(&path).unwrap();
    // A second save writes the same bytes.
    let again = scratch("off-again");
    file::save(&again, &loaded).unwrap();
    let (first, second) = (
        fs::read_to_string(&path).unwrap(),
        fs::read_to_string(&again).unwrap(),
    );
    fs::remove_file(path).unwrap();
    fs::remove_file(again).unwrap();
    assert_eq!(loaded, project);
    assert_eq!(first, second);
    let (_, device, particles) = particles_of(&loaded);
    assert!(particles.settings.start.is_none() && particles.settings.end.is_none());
    // Only Update is declared, and an omitted option stays omitted rather than taking a default
    // (the default End is on).
    assert_eq!(device.kind.stream().unwrap().outputs.len(), 1);
}

#[test]
fn set_particles_refuses_bad_settings_and_a_device_that_is_not_particles() {
    let (mut engine, device, target) = engine();
    let before = engine.project().clone();
    let good = particles_of(&before).2.settings.clone();
    let mut backwards = good.clone();
    backwards.bounds.x_max = backwards.bounds.x_min;
    let mut bad_address = good.clone();
    bad_address.update.address = OscAddress::Relative("/bad address".into());
    let mut crowded = good.clone();
    crowded.update.arguments = vec![TemplateArgument::point(PointField::X); 8];
    for settings in [backwards, bad_address, crowded] {
        assert!(
            engine
                .execute(Command::Edit(ProjectEdit::SetParticles {
                    device,
                    settings
                }))
                .is_err()
        );
        assert_eq!(engine.project(), &before);
    }
    assert!(
        engine
            .execute(Command::Edit(ProjectEdit::SetParticles {
                device: target,
                settings: good.clone(),
            }))
            .is_err()
    );
    assert!(
        engine
            .execute(Command::Edit(ProjectEdit::SetParticles {
                device: DeviceId(999),
                settings: good,
            }))
            .is_err()
    );
    assert_eq!(engine.project(), &before);
}

#[test]
fn a_particles_parameter_is_set_and_undone_like_any_other() {
    let (mut engine, device, _) = engine();
    let track = particles_of(engine.project()).0.id;
    let count = ParameterRef {
        track,
        device: DeviceRef::Chain(device),
        key: ParameterKey("count".into()),
    };
    engine
        .execute(Command::Edit(ProjectEdit::SetParameter {
            target: count.clone(),
            values: vec![(FieldKey("value".into()), 12.0)],
        }))
        .unwrap();
    assert_eq!(particles_of(engine.project()).2.values.points(), 12);
    assert!(
        engine
            .execute(Command::Edit(ProjectEdit::SetParameter {
                target: count,
                values: vec![(FieldKey("value".into()), 65.0)],
            }))
            .is_err()
    );
    assert_eq!(particles_of(engine.project()).2.values.points(), 12);
    engine.execute(Command::Undo).unwrap();
    assert_eq!(particles_of(engine.project()).2.values.points(), 5);
}

#[test]
fn adding_a_generator_to_a_group_or_an_output_is_refused() {
    let (mut engine, ..) = engine();
    let group = engine
        .project()
        .tracks
        .iter()
        .find(|t| t.kind == TrackKind::Group)
        .expect("the fixture has a group")
        .id;
    let output = engine.project().outputs[0].id;
    let before = engine.project().clone();
    for track in [group, output, TrackId(0)] {
        assert!(
            engine
                .execute(Command::Edit(ProjectEdit::AddDevice {
                    track,
                    kind: NewDevice::Particles,
                    before: None,
                }))
                .is_err()
        );
    }
    assert_eq!(engine.project(), &before);
    // On a track with clips it goes in, ahead of the Target.
    let clips = particles_of(engine.project()).0.id;
    engine
        .execute(Command::Edit(ProjectEdit::AddDevice {
            track: clips,
            kind: NewDevice::Particles,
            before: None,
        }))
        .unwrap();
    let chain = &engine.project().track(clips).unwrap().devices;
    assert_eq!(chain.len(), 3);
    assert!(matches!(chain[1].kind, DeviceKind::Particles(_)));
    assert!(matches!(chain[2].kind, DeviceKind::Target(_)));
}

// ---- A frame outgrows a datagram, proved against a real encoder. ----

/// The message a frame of `points` points would be, with every argument as its type says.
fn encoded_frame(template: &MessageTemplate, points: usize) -> usize {
    let mut args = vec![OscType::Int(points as i32)];
    for _ in 0..points {
        for argument in &template.arguments {
            args.push(match argument {
                TemplateArgument::Point { value_type, .. } => match value_type {
                    FieldType::Int => OscType::Int(0),
                    FieldType::Float => OscType::Float(0.0),
                    FieldType::Bool => OscType::Bool(true),
                    FieldType::String => OscType::String("0".repeat(15)),
                },
                TemplateArgument::Constant(OscArgument::Int(v)) => OscType::Int(*v),
                TemplateArgument::Constant(OscArgument::Float(v)) => OscType::Float(*v),
                TemplateArgument::Constant(OscArgument::Bool(v)) => OscType::Bool(*v),
                TemplateArgument::Constant(OscArgument::String(v)) => OscType::String(v.clone()),
            });
        }
    }
    let message = OscMessage {
        addr: template.address.text().to_owned(),
        args,
    };
    rosc::encoder::encode(&OscPacket::Message(message))
        .unwrap()
        .len()
}

#[test]
fn the_frame_byte_count_equals_what_the_encoder_makes_for_every_argument_type() {
    let settings = ParticlesSettings::default();
    let mixed = MessageTemplate {
        address: OscAddress::Absolute("/a/longer/frame/address".into()),
        arguments: vec![
            TemplateArgument::point(PointField::Id),
            TemplateArgument::Point {
                field: PointField::X,
                value_type: FieldType::Bool,
            },
            TemplateArgument::Constant(OscArgument::String("a".into())),
            TemplateArgument::Constant(OscArgument::String("abcd".into())),
            TemplateArgument::Constant(OscArgument::Bool(false)),
            TemplateArgument::Constant(OscArgument::Float(0.5)),
            TemplateArgument::Point {
                field: PointField::Slot,
                value_type: FieldType::String,
            },
        ],
    };
    for template in [
        settings.update.clone(),
        mixed,
        MessageTemplate {
            address: OscAddress::Relative("/n".into()),
            arguments: vec![],
        },
    ] {
        for points in [0, 1, 2, 3, 5, 31, 58, 59, 64] {
            assert_eq!(
                template.frame_bytes(points),
                encoded_frame(&template, points),
                "{} points of {:?}",
                points,
                template.address
            );
        }
    }
}

#[test]
fn the_default_frames_outgrow_one_datagram_between_58_and_59_points_as_encoded() {
    let update = ParticlesSettings::default().update;
    assert!(encoded_frame(&update, 58) <= DATAGRAM_LIMIT);
    assert!(encoded_frame(&update, 59) > DATAGRAM_LIMIT);
    let mut device = ParticlesDevice::default();
    device.settings.form = ParticleForm::Frame;
    assert_eq!(device.frame_capacity(), 58);
}

// ---- Limits shared with the generator contract. ----

#[test]
fn the_most_the_device_can_emit_fits_the_emitters_caps() {
    // Start, Update and End for every point in one tick.
    const { assert!(MAX_POINTS * 3 <= MAX_MESSAGES) };
    // The frame form's count and every point's arguments in one message, and the largest
    // per-point argument count that fits.
    const { assert!(MAX_POINTS * MAX_FRAME_POINT_ARGUMENTS < MAX_ARGS) };
    const { assert!(MAX_POINTS * (MAX_FRAME_POINT_ARGUMENTS + 1) >= MAX_ARGS) };
    // A per-point message takes at most the template limit, well within a message's cap.
    const { assert!(MAX_TEMPLATE_ARGUMENTS < MAX_ARGS) };
    // Every parameter is one argument, so a tick's value index is the parameter's own.
    let device = DeviceKind::Particles(Box::default());
    let slots = qtable_engine::generator::value_slots(&device);
    assert_eq!(slots.len(), ParticleParameter::ALL.len());
    for (index, (key, field)) in slots.iter().enumerate() {
        assert_eq!(key.0, ParticleParameter::ALL[index].key());
        assert_eq!(field.0, "value");
    }
}

#[test]
fn the_device_declares_a_stream_from_the_stored_device_alone() {
    let kind = DeviceKind::Particles(Box::default());
    assert_eq!(
        kind.stream().unwrap().outputs.len(),
        2,
        "Update and End, with Start off"
    );
}
