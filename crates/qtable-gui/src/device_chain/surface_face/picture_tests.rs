//! Pictures of faces the grid has to place, with no window: a voice, a layer with named values, long
//! names and a large mixer, as drawn in the face's design (accepted 2026-12-23), beside `face_pictures`.
use super::message_tests::{expand, picture, track_preset};
use super::reorder::{Drag, Landing};
use super::*;
use FieldControl::{Dial, Enum, NumberBox, Slider, Text, Toggle};
use qtable_engine::edit::MappingEdit;
use qtable_engine::engine::Engine;
use qtable_engine::model::{
    ControlRef, DefinitionData, DefinitionId, Device, DeviceKind, EnumOption, EventDef, EventRef,
    FieldKey, MidiMessage, MidiSource, SendMode, Source, SurfaceDevice, VariableValues,
};

/// An argument: its name, control, range and value.
type Argument = (&'static str, FieldControl, [f64; 2], f64);

fn field((name, control, range, value): Argument, parameter: bool) -> FieldDef {
    let whole = value.fract() == 0.0 && range[1] >= 1.0;
    let value_type = match control {
        Text => FieldType::String,
        Toggle | NumberBox | Enum => FieldType::Int,
        _ => FieldType::Float,
    };
    let key = FieldKey(name.to_lowercase().replace(' ', "_"));
    let mut field = FieldDef::new(key, value_type, parameter);
    field.name = name.into();
    field.control = control;
    field.default = match value_type {
        FieldType::String => OscArgument::String("rain.wav".into()),
        FieldType::Int if whole => OscArgument::Int(value as i32),
        _ => OscArgument::Float(value as f32),
    };
    if control == Enum {
        let options = [
            "One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight",
        ];
        let options = options.iter().take(range[1] as usize).enumerate();
        field.options = options
            .map(|(n, label)| EnumOption {
                label: (*label).into(),
                value: OscArgument::Int(n as i32 + 1),
            })
            .collect();
    } else if control != Text {
        field.range = Some(range);
    }
    field
}

fn entry_key(path: &str) -> EntryKey {
    EntryKey(path[1..].replace('/', "-"))
}

fn event(path: &str, name: &str, arguments: &[Argument]) -> EventDef {
    EventDef {
        key: entry_key(path),
        name: name.into(),
        path: OscAddress::Relative(path.into()),
        fields: arguments.iter().map(|a| field(*a, false)).collect(),
        description: String::new(),
        source: None,
        trigger_encoding: Default::default(),
    }
}

fn parameter(path: &str, name: &str, arguments: &[Argument]) -> ParameterDef {
    ParameterDef {
        key: entry_key(path),
        name: name.into(),
        path: OscAddress::Relative(path.into()),
        fields: arguments.iter().map(|a| field(*a, true)).collect(),
        send_mode: SendMode::Continuous,
        description: String::new(),
        source: None,
    }
}

/// A closed Surface of these entries, with variables of these names and values.
fn face(
    name: &str,
    events: Vec<EventDef>,
    parameters: Vec<ParameterDef>,
    variables: &[(&str, &str)],
) -> (App, DeviceId) {
    let mut definition = DefinitionData::new(DefinitionId(0), name);
    definition.events = events;
    definition.parameters = parameters;
    let mut project = crate::files::new_project();
    let id = DeviceId(9001);
    let definition = project.definitions.add(definition);
    let surface = DeviceKind::Surface(SurfaceDevice::new(definition));
    project.tracks[0].devices.push(Device::new(id, surface));
    let mut app = App::new(Engine::new(project).unwrap(), "120".into(), None);
    for (name, values) in variables {
        let add = SurfaceEdit::AddVariable {
            name: (*name).into(),
            values: VariableValues::parse(values).unwrap(),
        };
        run(&mut app, edit(id, add)).unwrap();
    }
    expand(&mut app, id, false);
    (app, id)
}

const UNIT: [f64; 2] = [0.0, 1.0];

fn voice() -> (App, DeviceId) {
    let play = [
        ("File", Text, UNIT, 0.0),
        ("Gain", Slider, UNIT, 0.8),
        ("Pan", Slider, UNIT, 0.5),
        ("Loop", Toggle, UNIT, 1.0),
        ("Start ms", NumberBox, [0.0, 60000.0], 0.0),
        ("Fade ms", NumberBox, [0.0, 10000.0], 250.0),
    ];
    let events = vec![event("/play", "Play", &play), event("/stop", "Stop", &[])];
    let parameters = [
        ("Gain", Slider, 0.8),
        ("Slope", Slider, 0.25),
        ("Angle", Dial, 0.5),
    ];
    let parameters = parameters.map(|(name, control, value)| {
        let path = format!("/{}", name.to_lowercase());
        parameter(&path, name, &[(name, control, UNIT, value)])
    });
    face("Voice", events, parameters.into(), &[("box", "0..48")])
}

fn layer() -> (App, DeviceId) {
    let cue = ("Cue", NumberBox, [0.0, 99.0], 3.0);
    let events = vec![
        event("/flash", "Flash", &[]),
        event("/cue", "Go Cue", &[cue]),
    ];
    let parameters = vec![
        parameter("/blend", "Blend", &[("Blend", Enum, [0.0, 4.0], 3.0)]),
        parameter("/opacity", "Opacity", &[("Opacity", Slider, UNIT, 0.6)]),
        parameter("/mode", "Mode", &[("Mode", Enum, [0.0, 3.0], 2.0)]),
        parameter("/strobe", "Strobe", &[("Strobe", Toggle, UNIT, 1.0)]),
    ];
    let variables = [("section", "strings, brass, all")];
    face("Layer", events, parameters, &variables)
}

fn mixer() -> (App, DeviceId) {
    let mut parameters = Vec::new();
    let mut group = |group: &str, entries: &[Argument]| {
        for entry in entries {
            let name = entry.0;
            let path = format!("/mix/{group}/{}", name.to_lowercase().replace(' ', "_"));
            parameters.push(parameter(&path, name, &[*entry]));
        }
    };
    for name in ["cue", "oneshot"] {
        group(
            name,
            &[
                ("Gain", Dial, UNIT, 0.7),
                ("HP", Toggle, UNIT, 1.0),
                ("HP Freq", Slider, [10.0, 2000.0], 120.0),
                ("Clip", Toggle, UNIT, 0.0),
                ("Drive", Slider, [1.0, 10.0], 2.5),
            ],
        );
    }
    for name in ["low", "mid", "high"] {
        group(
            name,
            &[
                ("On", Toggle, UNIT, 1.0),
                ("Freq", Slider, [20.0, 20000.0], 900.0),
                ("Gain", Dial, [-24.0, 12.0], -3.0),
                ("Q", Dial, [0.1, 10.0], 0.7),
            ],
        );
    }
    group(
        "comp",
        &[
            ("On", Toggle, UNIT, 0.0),
            ("Threshold", Slider, [-60.0, 0.0], -18.0),
            ("Ratio", Dial, [1.0, 20.0], 4.0),
            ("Attack ms", NumberBox, [0.0, 500.0], 10.0),
            ("Release ms", NumberBox, [0.0, 2000.0], 120.0),
            ("Makeup", Dial, [0.0, 24.0], 0.0),
        ],
    );
    group(
        "verb",
        &[
            ("On", Toggle, UNIT, 1.0),
            ("Size", Dial, UNIT, 0.6),
            ("Decay s", Slider, [0.1, 20.0], 2.4),
            ("Damp", Dial, UNIT, 0.4),
            ("Mix", Slider, UNIT, 0.2),
        ],
    );
    for name in ["tilt", "point"] {
        group(
            name,
            &[("Gain", Dial, UNIT, 0.5), ("Pan", Dial, [-1.0, 1.0], 0.0)],
        );
    }
    group(
        "out",
        &[
            ("Mute", Toggle, UNIT, 0.0),
            ("Lead ms", NumberBox, [0.0, 10000.0], 40.0),
            ("Limit", Toggle, UNIT, 1.0),
            ("Ceiling", Slider, [-12.0, 0.0], -1.0),
            ("Master", Dial, UNIT, 0.8),
        ],
    );
    let preset = ("Preset", NumberBox, [0.0, 99.0], 3.0);
    let events = vec![
        event("/mix/panic", "Panic", &[]),
        event("/mix/recall", "Recall", &[preset]),
    ];
    face("Mixer", events, parameters, &[])
}

/// What takes both rows, and arguments in every kind of row.
fn assorted() -> (App, DeviceId) {
    let eight = ("Shape", Enum, [0.0, 8.0], 7.0);
    let parameters = vec![
        parameter("/list/shape", "Shape", &[eight]),
        parameter("/key/on", "On", &[("On", Toggle, UNIT, 1.0)]),
        parameter("/key/off", "Off", &[("On", Toggle, UNIT, 0.0)]),
        parameter("/key/third", "Third", &[("On", Toggle, UNIT, 0.0)]),
        parameter(
            "/two/pair",
            "Pair",
            &[("Mix", Dial, UNIT, 0.25), ("On", Toggle, UNIT, 1.0)],
        ),
        parameter(
            "/two/three",
            "Three",
            &[
                ("Mix", Dial, UNIT, 0.25),
                ("Shape", Enum, [0.0, 3.0], 2.0),
                ("Gain", Slider, UNIT, 0.5),
            ],
        ),
        parameter("/six/more", "More", &[("Gain", Slider, UNIT, 0.5); 1]),
    ];
    let events = vec![
        event("/say/text", "Say", &[("Text", Text, UNIT, 0.0)]),
        event(
            "/say/twice",
            "Twice",
            &[("Gain", Dial, UNIT, 0.5), ("On", Toggle, UNIT, 1.0)],
        ),
    ];
    face(
        "Assorted",
        events,
        parameters,
        &[("a", "0..9"), ("b", "0..9"), ("c", "x, y")],
    )
}

/// `QTABLE_FACE_PICTURES=<folder> cargo test -p qtable-gui --features dev-hooks grid_pictures --
/// --ignored`.
#[test]
#[ignore = "writes pictures into QTABLE_FACE_PICTURES"]
fn grid_pictures() {
    let folder = std::env::var("QTABLE_FACE_PICTURES").expect("a folder");
    let folder = std::path::Path::new(&folder);
    for (name, (mut app, id)) in [
        ("voice", voice()),
        ("layer", layer()),
        ("mixer", mixer()),
        ("assorted", assorted()),
    ] {
        picture(&app, id, folder, name);
        if name != "mixer" {
            expand(&mut app, id, true);
            let first = surface(&app, id).unwrap().1.events()[0].key.clone();
            select_entry(&mut app, id, first);
            picture(&app, id, folder, &format!("{name}-open"));
        }
    }
    // The name on a low pad: under Map Mode's colour, and as the field that renames it.
    let (mut app, id) = assorted();
    app.map_mode.on = true;
    let track = app.project().tracks[0].id;
    let twice = surface(&app, id).unwrap().1.events()[1].key.clone();
    let mapping = MappingEdit::Add {
        source: Source::Midi(MidiSource {
            channel: 1,
            message: MidiMessage::Note(60),
        }),
        control: ControlRef::Event {
            track,
            event: EventRef {
                device: id,
                key: twice,
            },
        },
        min: 0.0,
        max: 1.0,
    };
    run(&mut app, ProjectEdit::EditMapping(mapping)).unwrap();
    picture(&app, id, folder, "assorted-map");
    app.map_mode.on = false;
    expand(&mut app, id, true);
    let say = surface(&app, id).unwrap().1.events()[0].key.clone();
    let _ = super::rename(&mut app, id, say);
    picture(&app, id, folder, "assorted-rename");
    // Pan on its way to between Send and Mute, and then to after Mute, at the end of its column.
    let (mut app, id) = track_preset();
    expand(&mut app, id, true);
    for (name, after) in [("before", false), ("after", true)] {
        let mut drag = Drag::held(id, EntryKey("pan".into()));
        let beside = EntryKey("mute".into());
        drag.over = Some(Landing { beside, after });
        app.device_chain.entry_drag = Some(drag);
        picture(&app, id, folder, &format!("track-drag-{name}"));
    }
}
