//! Controllers on a span: one on an end stops at the other, and one on Slide keeps the width.
use super::*;
use crate::Endpoint;
use qtable_engine::engine::Engine;
use qtable_engine::scheduler::{AutomationState, AutomationValue};
use std::time::Instant;

const LOW: u8 = 20;
const HIGH: u8 = 21;
const SLIDE: u8 = 22;

fn field(key: &str) -> FieldRef {
    FieldRef {
        parameter: ParameterRef {
            track: TrackId(1),
            device: DeviceRef::Chain(DeviceId(5)),
            key: ParameterKey("window".into()),
        },
        field: FieldKey(key.into()),
    }
}

/// A span over 0 to `top` holding `ends`, with a CC on Low, on High and on Slide.
fn mapped(kind: FieldType, top: f64, ends: [f64; 2]) -> Project {
    let mut definitions = Definitions::default();
    let mut device = NewDevice::Surface.build(DeviceId(5), &mut definitions);
    let mut fields = ["lo", "hi"].map(|key| FieldDef {
        range: Some([0.0, top]),
        ..FieldDef::new(FieldKey(key.into()), kind, true)
    });
    fields[0].joint = Some(JointControl::new(JointKind::Span, 2));
    let surface = definitions.get_mut(device.definition_id().unwrap());
    surface.unwrap().parameters.push(ParameterDef {
        key: EntryKey("window".into()),
        name: "Window".into(),
        path: OscAddress::Relative("/window".into()),
        fields: fields.into(),
        send_mode: SendMode::Continuous,
        description: String::new(),
        source: None,
    });
    let values = &mut device.surface_mut().unwrap().values;
    for (key, value) in ["lo", "hi"].into_iter().zip(ends) {
        values.set_number(&EntryKey("window".into()), &FieldKey(key.into()), value);
    }
    let mut track = Track::new(TrackId(1), "Lights", 0);
    track.route = Route::empty();
    track.devices.push(device);
    let mut project = Project {
        tracks: vec![track],
        definitions,
        ..Project::default()
    };
    for (number, control) in [
        (LOW, ControlRef::Argument(field("lo"))),
        (HIGH, ControlRef::Argument(field("hi"))),
        (
            SLIDE,
            ControlRef::Handle {
                control: field("lo"),
                handle: Handle::Slide,
            },
        ),
    ] {
        let facts = describe_value(&project, &control).unwrap();
        let (min, max) = learn_range(&control, &facts);
        let source = Source::Midi(MidiSource {
            channel: 1,
            message: MidiMessage::Cc(number),
        });
        let id = project.next_mapping_id().unwrap();
        let mut mapping = RemoteMapping::new(id, source, control, min, max);
        mapping.takeover = Takeover::None;
        mapping.validate(&project).unwrap();
        project.mappings.push(mapping);
    }
    project.validate().unwrap();
    project
}

struct Rig {
    engine: Engine,
    player: MappingResolver,
    driven: Vec<AutomationValue>,
}

impl Rig {
    fn new(project: Project) -> Self {
        Self {
            engine: Engine::new(project).unwrap(),
            player: MappingResolver::default(),
            driven: Vec::new(),
        }
    }

    /// One batch of CCs, each a number and its value. The span as it then stands.
    fn turn(&mut self, turns: &[(u8, u8)]) -> [f64; 2] {
        let events: Vec<_> = (turns.iter())
            .map(|&(number, value)| Envelope {
                endpoint: Endpoint::Keyboard,
                received_at: Instant::now(),
                sequence: 1,
                input: Input::Midi(vec![0xb0, number, value].into()),
            })
            .collect();
        let mut snapshot = self.engine.snapshot();
        snapshot.automation.clone_from(&self.driven);
        let mut actions = Vec::new();
        let project = self.engine.project();
        (self.player).receive_actions(&events, project, &snapshot, &mut actions);
        for action in actions {
            if let Action::Command(command) = action.value {
                self.engine.execute(command).unwrap();
            }
        }
        ["lo", "hi"].map(|key| self.engine.project().field(&field(key)).unwrap().value)
    }
}

#[test]
fn an_end_stops_at_the_other_also_where_both_move_in_one_batch() {
    let mut rig = Rig::new(mapped(FieldType::Float, 127.0, [20.0, 60.0]));
    assert_eq!(rig.turn(&[(LOW, 40)]), [40.0, 60.0]);
    assert_eq!(rig.turn(&[(LOW, 100)]), [60.0, 60.0]);
    assert_eq!(rig.turn(&[(LOW, 30)]), [30.0, 60.0]);
    assert_eq!(rig.turn(&[(HIGH, 10)]), [30.0, 30.0]);
    // High goes up first, so low has the room.
    assert_eq!(rig.turn(&[(HIGH, 90), (LOW, 80)]), [80.0, 90.0]);
}

/// The other end is where the clip has it, not where the set does.
#[test]
fn an_end_stops_where_a_clip_has_the_other() {
    let mut rig = Rig::new(mapped(FieldType::Float, 127.0, [20.0, 60.0]));
    rig.driven = vec![AutomationValue {
        field: field("hi"),
        value: 90.0,
        state: AutomationState::Following,
        clip: None,
    }];
    let mut snapshot = rig.engine.snapshot();
    snapshot.automation.clone_from(&rig.driven);
    let mut set = [(FieldKey("lo".into()), 100.0)];
    let project = rig.engine.project();
    project.stop_ends(&field("lo").parameter, &mut set, |at| {
        in_force(&snapshot, at)
    });
    assert_eq!(set[0].1, 90.0);
}

#[test]
fn slide_moves_both_ends_and_keeps_the_width_to_either_limit() {
    let mut rig = Rig::new(mapped(FieldType::Float, 127.0, [20.0, 60.0]));
    assert_eq!(rig.turn(&[(SLIDE, 0)]), [0.0, 40.0]);
    assert_eq!(rig.turn(&[(SLIDE, 127)]), [87.0, 127.0]);
    let [low, high] = rig.turn(&[(SLIDE, 64)]);
    assert!((high - low - 40.0).abs() < 1e-4 && (low - 87.0 * 64.0 / 127.0).abs() < 1e-4);
}

/// Whole numbers hold their width too, over the whole way there and back.
#[test]
fn slide_keeps_the_width_of_whole_numbers() {
    let mut rig = Rig::new(mapped(FieldType::Int, 10.0, [2.0, 5.0]));
    for value in (0..=127).chain((0..=127).rev()) {
        let [low, high] = rig.turn(&[(SLIDE, value)]);
        assert_eq!(high - low, 3.0, "at {value}");
    }
}

/// An encoder's steps are finer than a whole number, and still get it there.
#[test]
fn an_encoder_slides_whole_numbers_by_steps_smaller_than_one() {
    let mut project = mapped(FieldType::Int, 10.0, [2.0, 5.0]);
    project.mappings[2].mode = SourceMode::Relative(RelativeEncoding::TwosComplement);
    let mut rig = Rig::new(project);
    for _ in 0..300 {
        rig.turn(&[(SLIDE, 1)]);
    }
    assert_eq!(rig.turn(&[(SLIDE, 1)]), [7.0, 10.0]);
}
