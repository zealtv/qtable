//! A set with a control that takes several arguments and has one lane, for the tests and pictures of
//! that lane.
use qtable_engine::model::{
    ArgumentRef, AutomationEnvelope, BeatTime, Breakpoint, ColourControl, ColourModel, ColourSize,
    DeviceId, DeviceRef, EntryKey, FieldDef, FieldKey, FieldType, JointControl, JointKind,
    JointLane, Lane, OscAddress, ParameterDef, ParameterKey, PickedColour, Project, SendMode,
    TrackId, Way,
};

/// X, on which the control's one lane stands.
pub(crate) fn place(field: &str) -> ArgumentRef {
    ArgumentRef {
        device: DeviceRef::Chain(DeviceId(1)),
        parameter: ParameterKey("position".into()),
        field: FieldKey(field.into()),
    }
}

/// `project`, whose Position takes x and y from 0 to 100, with an XY on it that has one lane, and
/// `points` on that lane in the first track's first clip; with none, no lane.
pub(crate) fn placed(project: Project, points: Vec<Breakpoint>) -> Project {
    joined(project, JointKind::Xy, points)
}

/// The same with a span on them: x is its low and y its high.
pub(crate) fn spanned(project: Project, points: Vec<Breakpoint>) -> Project {
    joined(project, JointKind::Span, points)
}

/// A window that opens, slides, narrows to nothing and opens again.
pub(crate) fn opening() -> Vec<Breakpoint> {
    vec![
        at(0, [20.0, 40.0]),
        at(960, [30.0, 80.0]),
        at(1920, [50.0, 90.0]).curved(0.5),
        at(2880, [60.0, 60.0]),
        at(3840, [10.0, 70.0]),
    ]
}

fn joined(mut project: Project, kind: JointKind, points: Vec<Breakpoint>) -> Project {
    let position = project.definition_of_mut(DeviceId(1)).unwrap();
    let mut parameters = position.parameters.iter_mut();
    let position = parameters.find(|p| p.key.0 == "position").unwrap();
    position.fields[0].joint = Some(JointControl {
        lane: JointLane::One,
        ..JointControl::new(kind, 2)
    });
    let track = project.tracks.iter_mut().find(|t| t.id == TrackId(1));
    let clip = track.unwrap().slots[0].clip.as_mut().unwrap();
    let own = |lane: &Lane| {
        let target = lane.envelope().map(|envelope| &envelope.target);
        target.is_some_and(|target| target.parameter.0 == "position")
    };
    clip.lanes.retain(|lane| !own(lane));
    if !points.is_empty() {
        clip.lanes.push(Lane::Envelope(AutomationEnvelope {
            target: place("x"),
            points,
            region: None,
        }));
    }
    project.validate().unwrap();
    project
}

pub(crate) fn at(time: u64, [x, y]: [f64; 2]) -> Breakpoint {
    Breakpoint::new(BeatTime(time), x).with_rest([y])
}

/// A turn round a circle in two beats, a jump, a hold, and a straight line that starts slowly.
pub(crate) fn circle_and_line() -> Vec<Breakpoint> {
    let round = |step: u64| {
        let angle = std::f64::consts::TAU * (step as f64 / 8.0 + 0.5);
        let on = [angle.cos(), angle.sin()].map(|part| (50.0 + 30.0 * part).round());
        at(step * 240, on).smooth()
    };
    let mut points: Vec<_> = (0..=8).map(round).collect();
    points.push(at(1920, [10.0, 10.0]));
    points.push(at(2880, [10.0, 10.0]).curved(0.5));
    points.push(at(3840, [90.0, 10.0]));
    points
}

/// How the lane goes through each point.
pub(crate) fn ways(points: &[Breakpoint]) -> Vec<Way> {
    points.iter().map(|point| point.way).collect()
}

/// The argument `field` of the colour that `glowing` adds, whose one lane stands on `r`.
pub(crate) fn glow(field: &str) -> ArgumentRef {
    ArgumentRef {
        parameter: ParameterKey("glow".into()),
        ..place(field)
    }
}

/// The chips of the colour that `glowing` adds: red, green, blue and an empty one.
pub(crate) fn chips() -> Vec<Option<PickedColour>> {
    let chip = |hue| qtable_engine::model::colour_of([hue, 1.0, 1.0, 1.0]);
    vec![Some(chip(0.0)), Some(chip(120.0)), Some(chip(240.0)), None]
}

/// `project` with a Glow beside its Position: `count` Floats from 0 to 1 under a colour that has one lane
/// and `model`, and `points` on that lane in the first track's first clip; with none, no lane.
pub(crate) fn glowing(
    project: Project,
    (model, count): (ColourModel, usize),
    points: Vec<Breakpoint>,
) -> Project {
    let mut fields: Vec<_> = ["r", "g", "b", "a"][..count]
        .iter()
        .map(|key| FieldDef::new(FieldKey((*key).into()), FieldType::Float, true))
        .collect();
    let size = ColourSize::Swatch;
    fields[0].joint = Some(JointControl {
        palette: chips(),
        ..JointControl::new(
            JointKind::Colour(ColourControl {
                model,
                ..ColourControl::new(size)
            }),
            count,
        )
    });
    with_glow(project, fields, points)
}

/// As `glowing`, with one argument that holds the whole colour: an OSC colour, or its hex text.
pub(crate) fn glowing_whole(
    project: Project,
    value_type: FieldType,
    points: Vec<Breakpoint>,
) -> Project {
    let mut field = FieldDef::new(FieldKey("r".into()), value_type, true);
    let joint = JointControl::one_colour(value_type);
    field.joint = Some(JointControl {
        palette: chips(),
        ..joint
    });
    field.control = qtable_engine::model::Control::Colour;
    field.options.clear();
    field.default = value_type.default_argument();
    if value_type == FieldType::String {
        field.default = qtable_engine::model::OscArgument::String("#000000".into());
    }
    with_glow(project, vec![field], points)
}

fn with_glow(mut project: Project, fields: Vec<FieldDef>, points: Vec<Breakpoint>) -> Project {
    let definition = project.definition_of_mut(DeviceId(1)).unwrap();
    let glowing = ParameterDef {
        key: EntryKey("glow".into()),
        name: "Glow".into(),
        path: OscAddress::Relative("/glow".into()),
        description: String::new(),
        fields,
        send_mode: SendMode::Continuous,
        source: None,
    };
    definition.parameters.insert(0, glowing);
    let definition = definition.clone();
    for device in project.tracks.iter_mut().flat_map(|t| &mut t.devices) {
        if let Some(surface) = device.kind.surface_mut()
            && surface.definition == definition.id
        {
            surface.values.seed_all(&definition);
        }
    }
    let track = project.tracks.iter_mut().find(|t| t.id == TrackId(1));
    let clip = track.unwrap().slots[0].clip.as_mut().unwrap();
    if !points.is_empty() {
        // First, where every view of the clip shows it.
        clip.lanes.insert(
            0,
            Lane::Envelope(AutomationEnvelope {
                target: glow("r"),
                points,
                region: None,
            }),
        );
    }
    project.validate().unwrap();
    project
}

/// A colour's point: hue, saturation, brightness and alpha, and how it goes on.
pub(crate) fn lit(time: u64, colour: [f64; 4], way: Way) -> Breakpoint {
    Breakpoint {
        way,
        ..Breakpoint::new(BeatTime(time), colour[0]).with_rest(&colour[1..])
    }
}

/// Red to orange, a hold, a cut to blue, a hold, and a fade to white that has blue's hue.
pub(crate) fn red_orange_blue() -> Vec<Breakpoint> {
    let point = |step: u64, hue, sat| lit(step * 240, [hue, sat, 1.0, 1.0], Way::Plain);
    vec![
        point(0, 0.0, 1.0),
        point(6, 32.0, 1.0),
        point(8, 32.0, 1.0),
        point(8, 235.0, 0.85),
        point(12, 235.0, 0.85),
        point(16, 235.0, 0.0),
    ]
}
