//! The frozen format 30 reader against sets the format-30 writer saved, and what format 31 adds to
//! an argument, which every frozen reader refuses.
use crate::file::{self, FileError, scratch};
use crate::model::*;
use std::{fs, path::PathBuf};

fn fixtures() -> Vec<PathBuf> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/format-30");
    let mut paths: Vec<PathBuf> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    paths.sort();
    assert_eq!(paths.len(), 12, "fixtures went missing: {paths:?}");
    paths
}

fn read(name: &str) -> String {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    fs::read_to_string(root.join(name)).unwrap()
}

/// What the current writer saves for `project`.
fn saved(project: &Project) -> String {
    let path = scratch("v30-saved");
    file::save(&path, project).unwrap();
    let text = fs::read_to_string(&path).unwrap();
    let _ = fs::remove_file(path);
    text
}

#[test]
fn a_format_30_set_opens_and_saves_with_only_its_header_changed() {
    for path in fixtures() {
        let shown = path.display();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("version: 30,"), "{shown} is not format 30");
        let project = file::load(&path).unwrap_or_else(|e| panic!("{shown}: {e}"));
        let current = file::as_current(&text, 30);
        assert_eq!(project, file::parse(&current).unwrap(), "{shown}");
        assert!(saved(&project) == current, "{shown} saves differently");
        // Nothing turns into a joint control by itself on loading.
        for definition in project.definitions.iter() {
            let mut fields = definition.entries().flat_map(|(_, fields)| fields);
            assert!(fields.all(|field| field.joint.is_none()), "{shown}");
        }
    }
}

#[test]
fn the_frozen_reader_keeps_an_arguments_variable_and_send_at_play() {
    let project = file::parse(&read("format-30/variable-arguments.ron")).unwrap();
    let variables = project
        .definitions
        .iter()
        .flat_map(|d| d.entries())
        .flat_map(|(_, fields)| fields)
        .filter(|field| field.variable.as_deref() == Some("track"));
    assert_eq!(variables.count(), 2);
    let surfaces = project.tracks[0].surfaces(&project.definitions);
    let quiet = surfaces.map(|surface| surface.instance.send_at_play);
    assert_eq!(quiet.collect::<Vec<_>>(), [true, false]);
}

#[test]
fn the_frozen_reader_refuses_an_unknown_field_in_every_copied_type() {
    let widths = read("format-30/widths.ron");
    let preset = read("format-30/abletonosc-track.ron");
    let shared = read("format-30/shared-variables.ron");
    for (place, text, anchor) in [
        ("file", &widths, "version: 30,"),
        ("project", &widths, "lane_label_width: 300,"),
        (
            "definition",
            &shared,
            "id: (1),\n                name: \"Boxes\",",
        ),
        (
            "event",
            &shared,
            "path: Relative(\"/debug/id\"),\n                    ),\n                ],",
        ),
        (
            "parameter",
            &preset,
            "path: Absolute(\"/live/track/set/volume\"),",
        ),
        ("argument", &preset, "value_type: Int,"),
        ("track", &shared, "tracks: [\n            ("),
        ("slot", &shared, "slots: [\n                    ("),
        ("clip", &shared, "clip: ("),
        ("envelope", &shared, "Envelope(("),
        (
            "point",
            &shared,
            "points: [\n                                        (",
        ),
    ] {
        assert!(file::parse(text).is_ok(), "{place}");
        let planted = if place == "event" {
            // The anchor runs past the event's end, to pass over the message lane of the same path.
            text.replacen(anchor, &anchor.replacen(',', ", zz_unknown: 0,", 1), 1)
        } else {
            text.replacen(anchor, &format!("{anchor} zz_unknown: 0,"), 1)
        };
        assert_ne!(&planted, text, "{place}: no {anchor}");
        let error = file::parse(&planted).expect_err(place).to_string();
        assert!(error.contains("zz_unknown"), "{place}: {error}");
    }
}

#[test]
fn every_frozen_reader_refuses_a_joint_control() {
    let current = read("v31-joint-controls.ron");
    assert!(file::parse(&current).is_ok());
    for version in 24..=30 {
        let older = file::as_format(&current, version);
        let error = file::parse(&older)
            .expect_err("a joint control")
            .to_string();
        assert!(error.contains("`joint`"), "format {version}: {error}");
    }
}

#[test]
fn every_frozen_reader_refuses_a_colours_lane() {
    let current = read("v31-colour-lane.ron");
    assert!(file::parse(&current).is_ok());
    for version in 24..=30 {
        let older = file::as_format(&current, version);
        let error = file::parse(&older).expect_err("a colour").to_string();
        let new = ["`rest`", "`joint`"];
        assert!(
            new.iter().any(|field| error.contains(field)),
            "format {version}: {error}"
        );
    }
}

#[test]
fn every_frozen_reader_refuses_a_point_of_several_numbers() {
    let current = read("v31-paths.ron");
    for version in 24..=30 {
        let older = file::as_format(&current, version);
        let error = file::parse(&older).expect_err("a place").to_string();
        assert!(error.contains("`rest`"), "format {version}: {error}");
        let ordinary = file::as_format(&read("v31-joint-controls.ron"), version);
        let point = "points: [\n                                        (";
        assert!(ordinary.contains(point));
        let smooth = ordinary.replacen(point, &format!("{point} way: Smooth,"), 1);
        let error = file::parse(&smooth)
            .expect_err("a smooth point")
            .to_string();
        assert!(error.contains("`way`"), "format {version}: {error}");
    }
}

#[test]
fn every_frozen_reader_refuses_a_mapping_to_a_handle_and_reads_every_other() {
    let current = read("v12-mappings.ron");
    let now = file::parse(&current).unwrap().mappings;
    assert!(now.len() > 20);
    let solo = "control: TrackSolo((1)),";
    let hue = r#"control: Handle(
        control: (parameter: (track: (1), device: Chain((1)), key: "glow"), field: ("hue")),
        handle: Hue,
    ),"#;
    for version in 24..=30 {
        let older = file::as_format(&current, version);
        let was = file::parse(&older).unwrap_or_else(|e| panic!("format {version}: {e}"));
        assert_eq!(was.mappings, now, "format {version}");
        for (from, to, says) in [
            (solo, hue, "Handle"),
            ("takeover:", "zz_unknown: 0, takeover:", "zz_unknown"),
        ] {
            let planted = older.replacen(from, to, 1);
            assert_ne!(planted, older, "no {from}");
            let error = file::parse(&planted).expect_err(says).to_string();
            assert!(error.contains(says), "format {version}: {error}");
        }
    }
}

/// Everything a mapping of format 30 could drive is the same control now.
#[test]
fn the_frozen_reader_keeps_what_a_mapping_drives() {
    let (track, scene, device) = (TrackId(1), SceneId(2), DeviceId(3));
    let event = EventRef {
        device,
        key: EntryKey("go".into()),
    };
    let field = FieldKey("x".into());
    let mut controls = vec![
        ControlRef::Argument(FieldRef {
            parameter: ParameterRef {
                track,
                device: DeviceRef::Chain(device),
                key: ParameterKey("place".into()),
            },
            field: field.clone(),
        }),
        ControlRef::Event {
            track,
            event: event.clone(),
        },
        ControlRef::EventList { track, device },
        ControlRef::EventArgument {
            track,
            event,
            field,
        },
        ControlRef::ClipSlot { track, scene },
        ControlRef::Scene(scene),
        ControlRef::TrackSelect(track),
        ControlRef::TrackStop(track),
        ControlRef::TrackActivator(track),
        ControlRef::TrackSolo(track),
    ];
    controls.extend(SceneNavigation::ALL.map(ControlRef::SceneNavigation));
    controls.extend(TransportControl::ALL.map(ControlRef::Transport));
    for control in controls {
        let text = ron::to_string(&control).unwrap();
        let read: super::ControlRef30 = ron::from_str(&text).unwrap();
        assert_eq!(read.upgrade(), control, "{text}");
    }
}

#[test]
fn the_current_format_keeps_a_mapping_to_a_handle() {
    let text = read("v31-handle-mappings.ron");
    let project = file::parse(&text).unwrap();
    assert!(saved(&project) == text, "the writer saves it as it is");
    let glow = |field: &str| FieldRef {
        parameter: ParameterRef {
            track: TrackId(1),
            device: DeviceRef::Chain(DeviceId(1)),
            key: ParameterKey("glow".into()),
        },
        field: FieldKey(field.into()),
    };
    let handles = [Handle::Hue, Handle::Chip(2)].map(|handle| ControlRef::Handle {
        control: glow("hue"),
        handle,
    });
    let stored: Vec<_> = project.mappings.iter().map(|m| m.control.clone()).collect();
    assert_eq!(stored, handles);
}

#[test]
fn the_current_format_keeps_a_path() {
    let text = read("v31-paths.ron");
    let project = file::parse(&text).unwrap();
    assert!(saved(&project) == text, "the writer saves it as it is");
    let clip = project.tracks[0].clip(0).unwrap();
    let points = &clip.lanes[0].envelope().unwrap().points;
    let places: Vec<Vec<f64>> = points.iter().map(|p| p.numbers().collect()).collect();
    assert_eq!(
        places,
        [
            [0.0, -1.0],
            [0.5, 0.5],
            [1.0, -1.0],
            [0.25, 0.0],
            [0.25, 1.0]
        ]
    );
    let ways: Vec<_> = points.iter().map(|p| p.way == Way::Smooth).collect();
    assert_eq!(ways, [false, true, false, false, false]);
}

#[test]
fn the_current_format_keeps_a_colours_lane() {
    let text = read("v31-colour-lane.ron");
    let project = file::parse(&text).unwrap();
    assert!(saved(&project) == text, "the writer saves it as it is");
    let clip = project.tracks[0].clip(0).unwrap();
    let points = &clip.lanes[0].envelope().unwrap().points;
    let colours: Vec<Vec<f64>> = points.iter().map(|p| p.numbers().collect()).collect();
    assert_eq!(
        colours,
        [
            [0.0, 1.0, 1.0, 1.0],
            [120.0, 1.0, 0.5, 1.0],
            [350.0, 1.0, 1.0, 0.5],
            [10.0, 1.0, 1.0, 1.0],
            [235.0, 0.0, 1.0, 1.0],
        ]
    );
    let ways: Vec<_> = points.iter().map(|p| p.way).collect();
    assert_eq!(
        ways,
        [
            Way::Plain,
            Way::Rgb,
            Way::WheelShort,
            Way::WheelLong,
            Way::Plain
        ]
    );
}

#[test]
fn the_current_format_keeps_a_colour_as_one_value() {
    let text = read("v31-colour-type.ron");
    let project = file::parse(&text).unwrap();
    assert!(saved(&project) == text, "the writer saves it as it is");
    let definition = project.definitions.iter().next().unwrap();
    let field = &definition.events[0].fields[0];
    assert_eq!(field.default, OscArgument::Colour(Rgba([255; 4])));
    let hit = &project.tracks[0].clip(0).unwrap().events[0];
    let colour = Rgba([255, 136, 0, 204]);
    assert_eq!(hit.arguments, [OscArgument::Colour(colour)]);
}

#[test]
fn a_set_whose_whole_colour_is_not_one_is_refused() {
    let text = read("v31-colour-type.ron");
    for (from, to) in [
        ("Colour(\"#FF8800CC\")", "Colour(\"orange\")"),
        ("Colour(\"#FF8800CC\")", "Colour(\"#F80\")"),
        ("Colour(\"#FF8800CC\")", "Colour(4286578892)"),
        ("Colour(\"#FF8800CC\")", "Int(1)"),
        ("String(\"#0080FF\")", "String(\"sky\")"),
        ("alpha: true,", ""),
        ("model: Rgb,", "model: Hsv,"),
        ("takes: Arguments(1),", "takes: Arguments(1), lane: Each,"),
        ("4286578943.0", "4294967296.0"),
    ] {
        let changed = text.replacen(from, to, 1);
        assert_ne!(changed, text, "no {from}");
        assert!(file::parse(&changed).is_err(), "{to} opens");
    }
}

/// Each place of a set that can hold a colour, one at a time, in a set that is otherwise format 30's.
#[test]
fn every_older_format_refuses_a_colour_wherever_a_set_holds_one() {
    let plain = file::parse(&read("format-30/variable-arguments.ron")).unwrap();
    let colour = || OscArgument::Colour(Rgba::BLACK);
    let with = |change: &dyn Fn(&mut Project)| {
        let mut project = plain.clone();
        change(&mut project);
        super::refuse_colours(&project).map_err(|error| error.to_string())
    };
    assert_eq!(with(&|_| ()), Ok(()));
    let field = |project: &mut Project, change: &dyn Fn(&mut FieldDef)| {
        let id = project.definitions.iter().next().unwrap().id;
        let definition = project.definitions.get_mut(id).unwrap();
        change(&mut definition.parameters[0].fields[0]);
    };
    let block = || {
        let (path, arguments) = parse_message("/x #FF8800").unwrap();
        MessageBlock::single(path, arguments)
    };
    let device = |project: &mut Project, kind: DeviceKind| {
        project.tracks[0].devices[0].kind = kind;
    };
    let clip = |project: &mut Project, change: &dyn Fn(&mut Clip)| {
        let mut clip = Clip::new(ClipId(99), "C", BeatTime(960), LIVE_CLIP_PALETTE[0]).unwrap();
        change(&mut clip);
        project.tracks[0].slots[0].clip = Some(clip);
    };
    let places: [&dyn Fn(&mut Project); 8] = [
        &|p| field(p, &|f| f.value_type = FieldType::Colour),
        &|p| field(p, &|f| f.control = Control::Colour),
        &|p| field(p, &|f| f.default = colour()),
        &|p| {
            field(p, &|f| {
                f.options.push(EnumOption {
                    value: colour(),
                    label: "Black".into(),
                });
            });
        },
        &|p| {
            let row = TriggerRow {
                key: EntryKey("t".into()),
                name: String::new(),
                block: block(),
            };
            let triggers = TriggersDevice {
                entries: vec![row],
                ..Default::default()
            };
            device(p, DeviceKind::Triggers(triggers));
        },
        &|p| {
            let mut particles = ParticlesDevice::default();
            let update = &mut particles.settings.update.arguments;
            update.push(TemplateArgument::Constant(colour()));
            device(p, DeviceKind::Particles(Box::new(particles)));
        },
        &|p| {
            clip(p, &|clip| {
                clip.events.push(Event {
                    position: BeatTime(0),
                    definition: HitRef::Message(MessageKey("m1".into())),
                    arguments: vec![colour()],
                    variables: Default::default(),
                    chance: Default::default(),
                });
            });
        },
        &|p| {
            clip(p, &|clip| {
                clip.lanes.push(Lane::Message(MessageLane {
                    key: MessageKey("m1".into()),
                    block: block(),
                }));
            });
        },
    ];
    for (index, change) in places.into_iter().enumerate() {
        let error = with(change).expect_err(&format!("place {index}"));
        assert!(error.contains("needs format 31"), "{index}: {error}");
    }
    // Every older header asks.
    let text = read("v31-colour-type.ron");
    for version in 24..=30 {
        let mut old = events_only(&text).replace("version: 31", &format!("version: {version}"));
        if version <= 28 {
            old = old.replace("kind: Surface(", "kind: Target(");
        }
        let error = file::parse(&old).expect_err("an old header").to_string();
        assert!(error.contains("needs format 31"), "{version}: {error}");
    }
}

/// `text` without its parameters, their values and lanes: a set whose one colour is an event's.
fn events_only(text: &str) -> String {
    let mut project = file::parse(text).unwrap();
    let id = project.definitions.iter().next().unwrap().id;
    project.definitions.get_mut(id).unwrap().parameters.clear();
    let track = &mut project.tracks[0];
    for device in &mut track.devices {
        if let DeviceKind::Surface(surface) = &mut device.kind {
            surface.values = Default::default();
        }
    }
    let clip = track.slots[0].clip.as_mut().unwrap();
    clip.lanes.clear();
    clip.events.clear();
    saved(&project)
}

#[test]
fn a_set_whose_colours_do_not_fit_their_lane_is_refused() {
    let text = read("v31-colour-lane.ron");
    for (from, to, says) in [
        ("way: Rgb", "way: Smooth", "can't be smooth"),
        ("way: Rgb", "way: Sideways", "Sideways"),
        ("value: 350.0", "value: 361.0", "between 0"),
        (
            "takes: Arguments(4),",
            "takes: Arguments(4), lane: Each,",
            "holds one number",
        ),
    ] {
        let changed = text.replacen(from, to, 1);
        assert_ne!(changed, text, "no {from}");
        let error = file::parse(&changed).expect_err(says).to_string();
        assert!(error.contains(says), "{to}: {error}");
    }
    // A place's lane takes no fade.
    let faded = read("v31-paths.ron").replacen("way: Smooth", "way: Rgb", 1);
    let error = file::parse(&faded).expect_err("a fade").to_string();
    assert!(error.contains("no such fade"), "{error}");
}

#[test]
fn a_set_whose_path_does_not_fit_its_control_is_refused() {
    let text = read("v31-paths.ron");
    let refused = |from: &str, to: &str, says: &str| {
        let changed = text.replacen(from, to, 1);
        assert_ne!(changed, text, "no {from}");
        let error = file::parse(&changed).expect_err(says).to_string();
        assert!(error.contains(says), "{to}: {error}");
    };
    let lane = "takes: Arguments(2),";
    refused(lane, "takes: Arguments(2), lane: Each,", "holds one number");
    refused(
        "0.5,\n                                            ],",
        "0.5, 0.5,\n                                            ],",
        "holds 2 numbers",
    );
    refused("-1.0,", "-1.5,", "between -1");
    refused(
        "field: (\"x\")",
        "field: (\"y\")",
        "one lane is on its first",
    );
    refused("field: (\"x\")", "field: (\"on\")", "holds one number");
}

#[test]
fn the_current_format_keeps_a_joint_control_and_each_arguments_own() {
    let text = read("v31-joint-controls.ron");
    let project = file::parse(&text).unwrap();
    assert!(
        saved(&project) == text,
        "the current writer saves it as it is"
    );
    let place = &project.definitions.get(DefinitionId(1)).unwrap().parameters[0];
    let joints: Vec<_> = JointControl::all(&place.fields).collect();
    let xy = JointControl {
        kind: JointKind::Xy,
        takes: JointReach::Arguments(2),
        press: JointPress::Drag,
        release: JointRelease::Spring,
        lane: JointLane::Each,
        palette: Palette::new(),
    };
    assert_eq!(joints, [(1, &xy)]);
    let own: Vec<_> = place.fields.iter().map(|field| field.control).collect();
    assert_eq!(own, [Control::Toggle, Control::Slider, Control::Dial]);
}

#[test]
fn the_current_format_keeps_a_colours_settings() {
    let text = read("v31-joint-controls.ron");
    let project = file::parse(&text).unwrap();
    let definition = project.definitions.get(DefinitionId(1)).unwrap();
    let (first, joint) = JointControl::all(&definition.parameters[1].fields)
        .next()
        .unwrap();
    let clear = PickedColour {
        alpha: 0.5,
        ..PickedColour::new(235.0, 0.85, 1.0)
    };
    let palette = vec![Some(PickedColour::new(32.0, 1.0, 1.0)), None, Some(clear)];
    let colour = ColourControl {
        model: ColourModel::Hsv,
        ..ColourControl::new(ColourSize::Swatch)
    };
    let expected = JointControl {
        palette,
        lane: JointLane::Each,
        ..JointControl::new(JointKind::Colour(colour), 4)
    };
    assert_eq!((first, joint), (0, &expected));
    for (from, to, says) in [
        ("hue: 32.0,", "hue: 400.0,", "palette"),
        ("size: Swatch,", "size: Tiny,", "Tiny"),
        ("size: Swatch,", "size: Swatch, zz: 1,", "zz"),
        ("hue: 32.0,", "hue: 32.0, zz: 1,", "zz"),
        (
            "takes: Arguments(4),",
            "takes: Arguments(4), press: Drag,",
            "Press",
        ),
    ] {
        assert_eq!(text.matches(from).count(), 1, "{from}");
        let error = file::parse(&text.replace(from, to)).expect_err(to);
        assert!(error.to_string().contains(says), "{to}: {error}");
    }
}

#[test]
fn a_joint_controls_settings_left_out_are_jump_and_stay() {
    let text = read("v31-joint-controls.ron");
    let settings = |line: &&str| {
        !["press:", "release:"]
            .iter()
            .any(|s| line.trim().starts_with(s))
    };
    let bare = text.lines().filter(settings).collect::<Vec<_>>().join("\n");
    assert_ne!(bare, text);
    let project = file::parse(&bare).unwrap();
    let place = &project.definitions.get(DefinitionId(1)).unwrap().parameters[0];
    let (_, joint) = JointControl::all(&place.fields).next().unwrap();
    assert_eq!(
        (joint.press, joint.release),
        (JointPress::Jump, JointRelease::Stay)
    );
    assert!(saved(&project) == bare, "and the writer leaves them out");
    for (setting, to) in [
        ("press: Drag", "press: Hold"),
        ("release: Spring", "hold: 1"),
    ] {
        let error = file::parse(&text.replace(setting, to)).expect_err(to);
        assert!(matches!(error, FileError::Ron(_)), "{error}");
    }
}

#[test]
fn a_set_whose_joint_control_takes_what_it_cannot_is_refused() {
    let text = read("v31-joint-controls.ron");
    let takes = "takes: Arguments(2),";
    for (to, says) in [
        ("takes: Arguments(1),", "this many"),
        ("takes: Arguments(3),", "more arguments than follow"),
        ("takes: Arguments(18446744073709551615),", "more arguments"),
    ] {
        assert_eq!(text.matches(takes).count(), 1);
        let error = file::parse(&text.replace(takes, to)).expect_err(to);
        assert!(matches!(error, FileError::Model(_)), "{error}");
        assert!(error.to_string().contains(says), "{to}: {error}");
    }
    let error = file::parse(&text.replace("kind: Xy,", "kind: Zz,")).expect_err("no such kind");
    assert!(matches!(error, FileError::Ron(_)), "{error}");
}
