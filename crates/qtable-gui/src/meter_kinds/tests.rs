use super::*;
use qtable_engine::edit::{self, ProjectEdit};
use qtable_engine::model::{
    DeviceId, DeviceKind, DeviceRef, FieldKey, JointKind, NewDevice, ParticleBounds,
    ParticlesSettings,
};
use qtable_engine::sent::{OscColor, OscType};
use std::time::Instant;

mod way;

/// What `band` carries on the strip of its own track.
fn kind_of(project: &Project, band: &Band) -> Kind {
    let strip = band.source.track().unwrap_or(project.main.id);
    Kinds::new(project).of(strip, band)
}

fn example(name: &str) -> Project {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples")
        .join(name);
    qtable_engine::file::load(&path).unwrap()
}

fn band(address: &str, kind: MessageKind, source: Source, args: &[OscType]) -> Band {
    Band {
        address: address.into(),
        kind,
        count: 1,
        rate: 0.0,
        last_send: Instant::now(),
        last_value: None,
        last_args: LastArgs::of(args),
        source,
    }
}

/// The track and device of the Surface that declares `entry` at `path`, and the entry's key.
fn entry(project: &Project, path: &str) -> (TrackId, DeviceId, KeyId) {
    project
        .tracks
        .iter()
        .flat_map(|track| {
            track
                .surfaces(&project.definitions)
                .map(move |view| (track.id, view))
        })
        .find_map(|(track, view)| {
            let events = view.events().iter().map(|e| (&e.key, &e.path));
            let parameters = view.parameters().iter().map(|p| (&p.key, &p.path));
            events
                .chain(parameters)
                .find(|(_, at)| at.text() == path)
                .map(|(key, _)| (track, view.id(), KeyId::of(&key.0)))
        })
        .unwrap_or_else(|| panic!("{path} is declared"))
}

/// The kind of the parameter at `path`, sending `args`.
fn parameter(project: &Project, path: &str, args: &[OscType]) -> Kind {
    let (track, device, key) = entry(project, path);
    let source = Source::Parameter {
        track,
        device: DeviceRef::Chain(device),
        key,
    };
    kind_of(project, &band(path, MessageKind::Parameter, source, args))
}

fn floats(values: &[f32]) -> Vec<OscType> {
    values.iter().map(|v| OscType::Float(*v)).collect()
}

fn text(text: &str) -> OscType {
    OscType::String(text.into())
}

const COLOUR: OscType = OscType::Color(OscColor {
    red: 255,
    green: 136,
    blue: 0,
    alpha: 255,
});

const BIPOLAR: Range = Range {
    low: -1.0,
    high: 1.0,
};

/// Change the definition of the one parameter at `path`.
fn change(project: &mut Project, path: &str, with: impl FnOnce(&mut Vec<FieldDef>)) {
    let (_, device, key) = entry(project, path);
    let mut view = project.surface_view_mut(device).unwrap();
    let parameters = &mut view.definition_mut().parameters;
    let parameter = parameters
        .iter_mut()
        .find(|p| KeyId::of(&p.key.0) == key)
        .unwrap();
    with(&mut parameter.fields);
}

#[test]
fn the_pad_the_colours_and_the_span_are_what_their_controls_say() {
    let set = example("xy-colour-span.qtable");
    assert_eq!(
        parameter(&set, "/pad/place", &floats(&[0.5, 0.5])),
        Kind::Pad {
            at: 0,
            ranges: [Range::UNIT; 2]
        }
    );
    assert_eq!(
        parameter(&set, "/pad/spring", &floats(&[0.0, 0.0])),
        Kind::Pad {
            at: 0,
            ranges: [BIPOLAR; 2]
        }
    );
    // Three numbers, and four with alpha: a colour either way.
    let colour = Kind::Colour {
        at: 0,
        model: ColourModel::Rgb,
        ranges: [Range::UNIT; 3],
    };
    assert_eq!(
        parameter(&set, "/colour/lamp", &floats(&[1.0, 0.5, 0.0])),
        colour
    );
    assert_eq!(
        parameter(&set, "/colour/wash", &floats(&[1.0, 0.5, 0.0, 1.0])),
        colour
    );
    // One OSC colour, from a control and from a hit.
    assert_eq!(parameter(&set, "/value/glow", &[COLOUR]), whole_colour(0));
    let spans: Vec<_> = set
        .tracks
        .iter()
        .flat_map(|t| t.surfaces(&set.definitions))
        .flat_map(|view| view.parameters())
        .filter(|p| JointControl::all(&p.fields).any(|(_, j)| j.kind == JointKind::Span))
        .map(|p| p.path.text().to_owned())
        .collect();
    assert!(!spans.is_empty());
    for path in spans {
        assert!(
            matches!(
                parameter(&set, &path, &floats(&[0.2, 0.8])),
                Kind::Span { at: 0, .. }
            ),
            "{path}"
        );
    }
}

#[test]
fn sliders_toggles_and_lists_are_what_their_controls_say() {
    let set = example("surfaces.qtable");
    let number = |low, high| Kind::Number {
        at: 0,
        range: Some(Range { low, high }),
    };
    assert_eq!(
        parameter(&set, "/count", &[OscType::Int(3)]),
        number(0.0, 999.0)
    );
    assert_eq!(parameter(&set, "/gain", &floats(&[0.5])), number(0.0, 1.0));
    assert_eq!(
        parameter(&set, "/strobe", &[OscType::Bool(true)]),
        Kind::Switch { at: 0 }
    );
    assert_eq!(parameter(&set, "/blend", &[text("screen")]), Kind::Word);
    // A toggle that sends 0 and 1 is a switch too, and a list of numbers spans them.
    let mut set = set;
    change(&mut set, "/gain", |fields| {
        fields[0].control = Control::Toggle;
    });
    assert_eq!(
        parameter(&set, "/gain", &floats(&[1.0])),
        Kind::Switch { at: 0 }
    );
    change(&mut set, "/gain", |fields| {
        fields[0].control = Control::Enum;
        fields[0].options = [2.0, 8.0, 4.0]
            .map(|v| EnumOption {
                value: OscArgument::Float(v),
                label: v.to_string(),
            })
            .into();
    });
    assert_eq!(parameter(&set, "/gain", &floats(&[4.0])), number(2.0, 8.0));
}

#[test]
fn a_colour_sent_as_hex_text_is_a_colour_where_a_surface_says_so_and_a_word_elsewhere() {
    let mut set = example("xy-colour-span.qtable");
    change(&mut set, "/value/glow", |fields| {
        fields[0].value_type = FieldType::String;
        fields[0].default = OscArgument::String("#003C5A".into());
    });
    let hex = [text("#FF8800")];
    assert_eq!(parameter(&set, "/value/glow", &hex), whole_colour(0));
    let (track, ..) = entry(&set, "/value/glow");
    let clip = set.track(track).unwrap().slots.iter().flat_map(|s| &s.clip);
    let source = Source::clip(track, clip.map(|c| c.id).next().unwrap(), 0);
    for kind in [MessageKind::Event, MessageKind::Parameter] {
        assert_eq!(
            kind_of(&set, &band("/said", kind, source, &hex)),
            Kind::Word
        );
    }
}

#[test]
fn an_argument_that_sends_a_path_variable_stands_aside_and_moves_the_numbers_along() {
    let mut set = example("xy-colour-span.qtable");
    let box_number = |value_type| FieldDef {
        variable: Some("box".into()),
        ..FieldDef::new(FieldKey("box".into()), value_type, true)
    };
    change(&mut set, "/pad/place", |fields| {
        fields.insert(0, box_number(FieldType::Int));
    });
    let sent = [OscType::Int(3), OscType::Float(0.1), OscType::Float(0.9)];
    let pad = |at| Kind::Pad {
        at,
        ranges: [Range::UNIT; 2],
    };
    assert_eq!(parameter(&set, "/pad/place", &sent), pad(1));
    // Text is no number, so it moves none along.
    change(&mut set, "/pad/place", |fields| {
        fields[0] = box_number(FieldType::String);
    });
    assert_eq!(parameter(&set, "/pad/place", &sent), pad(0));
    // Past what a mark carries there is no pad to draw: what is carried is some numbers.
    change(&mut set, "/pad/place", |fields| {
        for n in 0..3 {
            let mut more = box_number(FieldType::Int);
            more.key = FieldKey(format!("more{n}"));
            fields.insert(0, more);
        }
    });
    assert!(matches!(
        parameter(&set, "/pad/place", &sent),
        Kind::Numbers { count: 4, .. }
    ));
}

#[test]
fn a_pad_beside_another_control_is_several_numbers_each_with_its_range() {
    let mut set = example("xy-colour-span.qtable");
    change(&mut set, "/pad/spring", |fields| {
        let mut size = FieldDef::new(FieldKey("size".into()), FieldType::Int, true);
        size.range = Some([1.0, 9.0]);
        fields.push(size);
    });
    let nine = Range {
        low: 1.0,
        high: 9.0,
    };
    assert_eq!(
        parameter(&set, "/pad/spring", &floats(&[0.0, 0.0, 3.0])),
        Kind::Numbers {
            count: 3,
            ranges: [Some(BIPOLAR), Some(BIPOLAR), Some(nine), None]
        }
    );
}

#[test]
fn a_hit_takes_the_ranges_of_the_event_its_address_names() {
    let set = example("xy-colour-span.qtable");
    let (track, device, _) = entry(&set, "/value/flash");
    let clip = {
        let track = set.track(track).unwrap();
        let clips = track.slots.iter().filter_map(|slot| slot.clip.as_ref());
        clips.map(|clip| clip.id).next().unwrap()
    };
    let hit = |set: &Project, address: &str, args: &[OscType]| {
        let source = Source::hit(track, clip, 0, Some(device));
        kind_of(set, &band(address, MessageKind::Event, source, args))
    };
    assert_eq!(hit(&set, "/value/flash", &[COLOUR]), whole_colour(0));
}

#[test]
fn among_a_surface_s_events_the_address_says_which_was_hit() {
    // One Surface under `/{box}`, whose clip pins the box on each hit of `/debug/id`.
    let mut set = example("path-variable.qtable");
    let (track, device, _) = entry(&set, "/debug/id");
    let clip = {
        let track = set.track(track).unwrap();
        let mut clips = track.slots.iter().filter_map(|slot| slot.clip.as_ref());
        let pins = |clip: &&qtable_engine::model::Clip| {
            clip.events.iter().any(|hit| !hit.variables.is_empty())
        };
        clips.find(pins).unwrap().id
    };
    let velocity = |high: f64| {
        let mut field = FieldDef::new(FieldKey("v".into()), FieldType::Float, false);
        field.range = Some([0.0, high]);
        field.control = Control::Slider;
        vec![field]
    };
    let mut view = set.surface_view_mut(device).unwrap();
    let events = &mut view.definition_mut().events;
    events[0].fields = velocity(127.0);
    for (key, path, high) in [("short", "/id", 1.0), ("kick", "/hit", 10.0)] {
        events.push(EventDef {
            key: EntryKey(key.into()),
            path: OscAddress::Relative(path.into()),
            fields: velocity(high),
            ..events[0].clone()
        });
    }
    let hit = |address: &str| {
        let source = Source::hit(track, clip, 0, Some(device));
        let sent = floats(&[0.5]);
        kind_of(&set, &band(address, MessageKind::Event, source, &sent))
    };
    let dots = |high| Kind::Hit {
        ranges: [Some(Range { low: 0.0, high }), None, None, None],
    };
    let unknown = Kind::Hit {
        ranges: Ranges::default(),
    };
    // At the Surface's own box, then at one only a hit pins: `/id` ends the address too.
    assert_eq!(hit("/0/debug/id"), dots(127.0));
    assert_eq!(hit("/0/id"), dots(1.0));
    assert_eq!(hit("/2/debug/id"), dots(127.0));
    // At a box only an envelope could reach, a path that ends one event's address finds it, and
    // one that ends two finds neither.
    assert_eq!(hit("/77/hit"), dots(10.0));
    assert_eq!(hit("/77/debug/id"), unknown);
    assert_eq!(hit("/nowhere"), unknown);
}

#[test]
fn a_bang_finds_its_event_by_key_whatever_its_address() {
    let set = example("xy-colour-span.qtable");
    let (track, device, key) = entry(&set, "/value/flash");
    let source = Source::Control {
        track,
        device: DeviceRef::Chain(device),
        key,
    };
    let sent = band("/elsewhere", MessageKind::Event, source, &[text("#FF8800")]);
    assert_eq!(kind_of(&set, &sent), whole_colour(0));
}

#[test]
fn where_nothing_declares_the_types_say_and_nothing_is_guessed() {
    let set = example("surfaces.qtable");
    let output = Source::Output(set.outputs[0].id);
    let gone = Source::Parameter {
        track: TrackId(987_654),
        device: DeviceRef::Chain(DeviceId(1)),
        key: KeyId(1),
    };
    for source in [output, gone] {
        let says = |kind, args: &[OscType]| kind_of(&set, &band("/said", kind, source, args));
        let one = Kind::Number { at: 0, range: None };
        let some = |count| Kind::Numbers {
            count,
            ranges: Ranges::default(),
        };
        let hit = Kind::Hit {
            ranges: Ranges::default(),
        };
        use MessageKind::{Event, Parameter};
        assert_eq!(says(Parameter, &floats(&[0.5])), one);
        assert_eq!(says(Parameter, &[OscType::Int(64)]), one);
        assert_eq!(says(Parameter, &floats(&[0.5, 0.5])), some(2), "not a pad");
        assert_eq!(says(Parameter, &floats(&[1.0; 3])), some(3), "not a colour");
        assert_eq!(says(Parameter, &floats(&[1.0; 6])), some(4));
        assert_eq!(says(Event, &floats(&[0.5])), hit);
        assert_eq!(says(Event, &[]), hit);
        assert_eq!(says(Event, &[text("go"), OscType::Int(1)]), hit);
        for kind in [Event, Parameter] {
            assert_eq!(says(kind, &[text("go")]), Kind::Word);
            assert_eq!(says(kind, &[text("#FF8800")]), Kind::Word);
            assert_eq!(says(kind, &[COLOUR]), whole_colour(0));
            for flag in [true, false] {
                assert_eq!(says(kind, &[OscType::Bool(flag)]), Kind::Switch { at: 0 });
            }
        }
    }
}

/// A set with a Particles device, whose settings `with` changes, and the kind of what its `output` sends.
fn point(
    output: ParticleOutput,
    args: &[OscType],
    with: impl FnOnce(&mut ParticlesSettings),
) -> Kind {
    let mut set = Project::default();
    edit::apply(&mut set, ProjectEdit::AddTrack { name: "P".into() }).unwrap();
    let track = set.tracks.last().unwrap().id;
    let add = ProjectEdit::AddDevice {
        track,
        kind: NewDevice::Particles,
        at: None,
    };
    edit::apply(&mut set, add).unwrap();
    let on = set.tracks.iter_mut().find(|t| t.id == track).unwrap();
    let mut devices = on.devices.iter_mut();
    let device = devices.find(|d| d.particles().is_some()).unwrap();
    let DeviceKind::Particles(particles) = &mut device.kind else {
        unreachable!()
    };
    with(&mut particles.settings);
    let source = Source::generator(track, device.id, output.key());
    let kind = match output {
        ParticleOutput::Update => MessageKind::Parameter,
        _ => MessageKind::Event,
    };
    kind_of(&set, &band("/pt", kind, source, args))
}

#[test]
fn a_point_s_x_and_y_stand_in_its_device_s_bounds_and_its_other_numbers_in_none() {
    use ParticleOutput::{End, Start, Update};
    let room = |settings: &mut ParticlesSettings| {
        settings.bounds = ParticleBounds {
            x_min: -5.0,
            x_max: 5.0,
            y_min: 0.0,
            y_max: 3.0,
        };
    };
    let x = Some(Range {
        low: -5.0,
        high: 5.0,
    });
    let y = Some(Range {
        low: 0.0,
        high: 3.0,
    });
    let one = [
        OscType::Int(7),
        OscType::Float(1.0),
        OscType::Float(2.0),
        OscType::Float(0.5),
        OscType::Int(1),
    ];
    let several = |ranges| Kind::Numbers { count: 4, ranges };
    let moved = several([None, x, y, None]);
    assert_eq!(point(Update, &one, room), moved);

    // In a frame, the count comes first.
    let mut frame = vec![OscType::Int(2)];
    frame.extend(one.iter().chain(&one).cloned());
    let framed = point(Update, &frame, |settings| {
        room(settings);
        settings.form = ParticleForm::Frame;
    });
    assert_eq!(framed, several([None, None, x, y]));
    // And the points follow one another.
    let places = [4, 1, 2, 3].map(|n| OscType::Float(n as f32));
    let framed = point(Update, &places, |settings| {
        room(settings);
        settings.form = ParticleForm::Frame;
        settings.update.arguments = vec![TemplateArgument::point(PointField::X)];
    });
    assert_eq!(framed, several([None, x, x, x]));

    // A Start says where the point appears. An End has only its id.
    let started = point(Start, &one, |settings| {
        room(settings);
        settings.start = Some(settings.update.clone());
    });
    let ranges = [None, x, y, None];
    assert_eq!(started, Kind::Hit { ranges });
    let ended = point(End, &one[..1], room);
    let ranges = Ranges::default();
    assert_eq!(ended, Kind::Hit { ranges });

    // One number alone is a number, in its bounds.
    let alone = point(Update, &one[1..2], |settings| {
        room(settings);
        settings.update.arguments = vec![TemplateArgument::point(PointField::X)];
    });
    assert_eq!(alone, Kind::Number { at: 0, range: x });
}

#[test]
fn an_argument_is_described_by_its_field_and_a_nameless_one_by_the_control_that_takes_it() {
    let mut project = example("xy-colour-span.qtable");
    let source = |project: &Project, path: &str| {
        let (track, device, key) = entry(project, path);
        let device = DeviceRef::Chain(device);
        Source::Parameter { track, device, key }
    };
    let says = |project: &Project, path: &str, argument| {
        described(project, source(project, path), path, argument)
    };
    let of = |name: &str, range| Some((name.to_owned(), Some(range)));
    assert_eq!(says(&project, "/pad/spring", 1), of("y", [-1.0, 1.0]));
    assert_eq!(says(&project, "/pad/spring", 2), None, "it sends two");
    let nameless = |fields: &mut Vec<FieldDef>| {
        fields.iter_mut().for_each(|field| field.name.clear());
    };
    change(&mut project, "/pad/spring", nameless);
    assert_eq!(says(&project, "/pad/spring", 0), of("X", [-1.0, 1.0]));
    assert_eq!(says(&project, "/pad/spring", 1), of("Y", [-1.0, 1.0]));
    let output = Source::Output(project.outputs[0].id);
    assert_eq!(described(&project, output, "/pad/spring", 0), None);
}
