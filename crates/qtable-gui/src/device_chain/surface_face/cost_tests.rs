//! A measurement, not a check: what a moving control costs per frame on a face of forty entries, closed,
//! open on the entry that moves, and open with nothing selected. Run by hand, in release, because a debug build says nothing about speed:
//!
//! ```text
//! cargo test -p qtable-gui --features dev-hooks --release face_cost -- --ignored --nocapture
//! ```
//!
//! Each frame takes two times: **update**, one drag step of a slider through the app's own
//! `update`, and **view**, building the device's widgets, laying them out in the tree kept from the
//! frame before and drawing them on the test renderer. With `QTABLE_FACE_COST_SET=<set file>` it also measures the three largest
//! Surfaces of that set, read into memory with each Output pointed at this machine's discard port.
//!
//! `face_cost_of_forty_of_a_kind` compares the controls that take several arguments with sliders, forty of
//! one kind on a face, every argument driven by the clip that plays.
use super::*;
use crate::control_focus::View;
use crate::messages::Message;
use iced::advanced::widget::Tree;
use iced::advanced::{Layout, layout, mouse, renderer};
use iced::{Rectangle, Size};
use qtable_engine::engine::Engine;
use qtable_engine::model::{
    ArgumentRef, AutomationEnvelope, BeatTime, Breakpoint, Clip, ClipId, ColourControl,
    ColourModel, ColourSize, Control, DefinitionData, DefinitionId, Device, DeviceKind, DeviceRef,
    EventDef, FieldKey, JointControl, JointKind, LIVE_CLIP_PALETTE, Lane, ParameterKey, Project,
    SendMode, SurfaceDevice, UdpMode,
};
use qtable_engine::scheduler::{AutomationState, AutomationValue};
use std::time::Instant;

const FRAMES: usize = 400;
const WARM_UP: usize = 40;
const DRAWN: Size = Size::new(6000.0, 200.0);

/// Ten events and thirty sliders, each with two arguments, under one Target Path.
pub(super) fn forty_entries() -> DefinitionData {
    let field = |key: &str, parameter: bool, control: Control| {
        let mut field = FieldDef::new(FieldKey(key.into()), FieldType::Float, parameter);
        field.name = key.into();
        field.control = control;
        field.range = Some([0.0, 1.0]);
        field
    };
    let mut definition = DefinitionData::new(DefinitionId(0), "Forty");
    for n in 0..10 {
        definition.events.push(EventDef {
            key: EntryKey(format!("e{n}")),
            name: format!("Event {n}"),
            path: OscAddress::Relative(format!("/event/{n}")),
            fields: vec![field("level", false, Control::NumberBox)],
            description: String::new(),
            source: None,
            trigger_encoding: Default::default(),
        });
    }
    for n in 0..30 {
        definition.parameters.push(ParameterDef {
            key: EntryKey(format!("p{n}")),
            name: format!("Param {n}"),
            path: OscAddress::Relative(format!("/param/{n}")),
            fields: vec![
                field("gain", true, Control::Slider),
                field("tone", true, Control::Slider),
            ],
            send_mode: SendMode::Continuous,
            description: String::new(),
            source: None,
        });
    }
    definition
}

/// Every Output on this machine's discard port, where nothing listens.
fn unheard(project: &mut Project) {
    let outputs = std::iter::once(&mut project.main).chain(&mut project.outputs);
    for output in outputs {
        if let Some(sends) = output.output.as_mut() {
            sends.destination.host = "127.0.0.1".into();
            sends.destination.port = 9;
            sends.destination.mode = UdpMode::Unicast;
        }
    }
}

fn app_of(project: Project) -> App {
    App::new(Engine::new(project).unwrap(), "120".into(), None)
}

/// A slider or dial of the Surface `id` with a control of its own.
fn a_slider(app: &App, id: DeviceId) -> Option<(FaceField, [f64; 2])> {
    let (_, surface) = surface(app, id)?;
    surface.parameters().iter().find_map(|p| {
        let field = p
            .fields
            .iter()
            .find(|f| f.has_control() && matches!(f.control, Control::Slider | Control::Dial))?;
        let spec = field.spec();
        let key = FaceField {
            device: id,
            entry: p.key.clone(),
            field: field.key.clone(),
            parameter: true,
        };
        Some((key, [spec.min, spec.max]))
    })
}

fn summary(micros: &mut [f64]) -> String {
    micros.sort_by(f64::total_cmp);
    let at = |p: f64| micros[((micros.len() as f64 - 1.0) * p).round() as usize];
    format!("median {:6.0} us   p95 {:6.0} us", at(0.5), at(0.95))
}

/// What stands beside the face while its control moves.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Beside {
    Closed,
    /// The editor, on the entry that moves.
    Entry,
    /// The editor with nothing selected, as when a controller or an envelope moves the control.
    Nothing,
}

fn measure_all(name: &str, app: &mut App, id: DeviceId, renderer: &mut iced::Renderer) {
    for beside in [Beside::Closed, Beside::Entry, Beside::Nothing] {
        let expanded = beside != Beside::Closed;
        run(
            app,
            ProjectEdit::SetDeviceExpanded {
                device: id,
                expanded,
            },
        );
        measure(name, beside, app, id, renderer);
    }
}

/// Builds, lays out and draws the device once, and gives the microseconds it took.
fn view(app: &App, id: DeviceId, tree: &mut Tree, renderer: &mut iced::Renderer) -> f64 {
    let started = Instant::now();
    let device = app.project().device(id).unwrap().1;
    let mut widget = super::super::frame::device(app, device, View::Track);
    // One tree from frame to frame, as in the app: a text that hasn't changed is not shaped again.
    tree.diff(&widget);
    let limits = layout::Limits::new(Size::ZERO, DRAWN);
    let node = widget.as_widget_mut().layout(tree, renderer, &limits);
    widget.as_widget().draw(
        tree,
        renderer,
        &iced::Theme::Dark,
        &renderer::Style::default(),
        Layout::new(&node),
        mouse::Cursor::Unavailable,
        &Rectangle::with_size(DRAWN),
    );
    let viewed = started.elapsed();
    iced::advanced::Renderer::reset(renderer, Rectangle::with_size(DRAWN));
    viewed.as_secs_f64() * 1e6
}

fn measure(name: &str, beside: Beside, app: &mut App, id: DeviceId, renderer: &mut iced::Renderer) {
    let entries = surface_keys(app, id).len();
    let Some((key, [min, max])) = a_slider(app, id) else {
        return;
    };
    let (mut updates, mut views) = (Vec::new(), Vec::new());
    let mut tree = Tree::empty();
    for frame in 0..WARM_UP + FRAMES {
        let value = min + (max - min) * (frame % 100) as f64 / 100.0;
        let action = Action::Value(key.clone(), value, false);
        let message = Message::Device(crate::device_chain::Action::Surface(action));
        let started = Instant::now();
        let _ = crate::update::update(app, message);
        if beside == Beside::Nothing {
            clear_entry(app, id);
        }
        let updated = started.elapsed();
        let viewed = view(app, id, &mut tree, renderer);
        if frame >= WARM_UP {
            updates.push(updated.as_secs_f64() * 1e6);
            views.push(viewed);
        }
    }
    println!("{name}, {beside:?} ({entries} entries)");
    println!("  update  {}", summary(&mut updates));
    println!("  view    {}", summary(&mut views));
}

#[test]
#[ignore = "a measurement, not a check: see the module's comment for how to run it"]
fn face_cost_while_a_control_moves() {
    let mut renderer = crate::grid::test_renderer();
    let mut project = crate::files::new_project();
    unheard(&mut project);
    let id = DeviceId(900);
    let definition = project.definitions.add(forty_entries());
    project.tracks[0].devices.push(Device::new(
        id,
        DeviceKind::Surface(SurfaceDevice::new(definition)),
    ));
    let track = project.tracks[0].id;
    let mut app = app_of(project);
    let select = crate::grid::Action::SelectTrack(track, false);
    let _ = crate::update::update(&mut app, Message::Grid(select));
    for _ in 0..3 {
        measure_all("Forty", &mut app, id, &mut renderer);
    }
    let Ok(path) = std::env::var("QTABLE_FACE_COST_SET") else {
        return;
    };
    let mut project = qtable_engine::file::load(path).expect("the set reads");
    unheard(&mut project);
    // The three with the most entries.
    let entries = |s: &SurfaceView| s.events().len() + s.parameters().len();
    let mut surfaces: Vec<_> = project
        .tracks
        .iter()
        .flat_map(|t| {
            t.surfaces(&project.definitions)
                .map(|s| (entries(&s), t.id, s.id()))
        })
        .collect();
    surfaces.sort_by_key(|(entries, ..)| std::cmp::Reverse(*entries));
    surfaces.truncate(3);
    let mut app = app_of(project);
    for (_, track, id) in surfaces {
        let select = crate::grid::Action::SelectTrack(track, false);
        let _ = crate::update::update(&mut app, Message::Grid(select));
        let name = app.project().device(id).unwrap().1.name.clone();
        measure_all(&name, &mut app, id, &mut renderer);
    }
}

/// Forty parameters of `count` arguments under the control `kind`, or that many sliders each, and a clip
/// that plays and drives them all: eight points a lane, smooth where a lane can be.
fn forty_of(kind: Option<JointKind>, count: usize) -> (App, DeviceId) {
    let mut project = crate::files::new_project();
    unheard(&mut project);
    let id = DeviceId(900);
    let mut definition = DefinitionData::new(DefinitionId(0), "Forty");
    let mut lanes = Vec::new();
    for n in 0..40 {
        let mut fields: Vec<_> = (0..count)
            .map(|at| {
                let key = FieldKey(format!("a{at}"));
                let mut field = FieldDef::new(key, FieldType::Float, true);
                field.name = format!("a{at}");
                field.control = Control::Slider;
                field.range = Some([0.0, 1.0]);
                field
            })
            .collect();
        fields[0].joint = kind.map(|kind| JointControl::new(kind, count));
        let numbers = match kind {
            Some(JointKind::Colour(_)) => 4,
            Some(_) => count,
            None => 1,
        };
        for field in fields.iter().take(if kind.is_some() { 1 } else { count }) {
            let points = (0..8_u32).map(|i| {
                // In order, so that a span can hold them.
                let number = |at: usize| (f64::from(i % 4) + at as f64) / 8.0;
                let rest: Vec<_> = (1..numbers).map(number).collect();
                let point = Breakpoint::new(BeatTime(u64::from(i) * 480), number(0));
                let point = point.with_rest(rest);
                match kind {
                    Some(JointKind::Xy) => point.smooth(),
                    _ => point,
                }
            });
            lanes.push(Lane::Envelope(AutomationEnvelope {
                target: ArgumentRef {
                    device: DeviceRef::Chain(id),
                    parameter: ParameterKey(format!("p{n}")),
                    field: field.key.clone(),
                },
                points: points.collect(),
                region: None,
            }));
        }
        definition.parameters.push(ParameterDef {
            key: EntryKey(format!("p{n}")),
            name: format!("Param {n}"),
            path: OscAddress::Relative(format!("/param/{n}")),
            fields,
            send_mode: SendMode::Continuous,
            description: String::new(),
            source: None,
        });
    }
    let definition = project.definitions.add(definition);
    let track = &mut project.tracks[0];
    track.devices.push(Device::new(
        id,
        DeviceKind::Surface(SurfaceDevice::new(definition)),
    ));
    let mut clip = Clip::new(ClipId(900), "Forty", BeatTime(3840), LIVE_CLIP_PALETTE[0]).unwrap();
    clip.lanes = lanes;
    track.slots[0].clip = Some(clip);
    let track = track.id;
    let mut app = app_of(project);
    let select = crate::grid::Action::SelectTrack(track, false);
    let _ = crate::update::update(&mut app, Message::Grid(select));
    let mut tracks = app.snapshot.tracks.iter_mut();
    tracks.find(|t| t.id == track).unwrap().playing_slot = Some(0);
    (app, id)
}

/// What the engine reports `frame` frames on, with every argument following the clip or, `held`, taken by
/// a hand while the clip goes on.
fn drive(app: &mut App, id: DeviceId, count: usize, held: bool, frame: usize) {
    let track = app.project().device(id).unwrap().0.id;
    let at = (frame % 100) as f64 / 200.0;
    let driven = (0..40).flat_map(|n| (0..count).map(move |arg| (n, arg)));
    app.snapshot.automation = driven
        .map(|(n, arg)| {
            let (entry, field) = (EntryKey(format!("p{n}")), FieldKey(format!("a{arg}")));
            let value = at + arg as f64 / 8.0;
            AutomationValue {
                field: collapsed::field_ref(track, id, &entry, &field),
                value,
                state: if held {
                    AutomationState::Overridden
                } else {
                    AutomationState::Following
                },
                clip: held.then_some(value),
            }
        })
        .collect();
}

#[test]
#[ignore = "a measurement, not a check: see the module's comment for how to run it"]
fn face_cost_of_forty_of_a_kind() {
    let mut renderer = crate::grid::test_renderer();
    let colour = |size| {
        let model = ColourModel::Rgb;
        Some(JointKind::Colour(ColourControl {
            model,
            ..ColourControl::new(size)
        }))
    };
    let kinds = [
        ("a slider", None, 1),
        ("two sliders", None, 2),
        ("three sliders", None, 3),
        ("a pad", Some(JointKind::Xy), 2),
        ("a span", Some(JointKind::Span), 2),
        ("a swatch", colour(ColourSize::Swatch), 3),
        ("a colour", colour(ColourSize::Picker), 3),
    ];
    let mut faces = kinds.map(|(name, kind, count)| {
        let (app, id) = forty_of(kind, count);
        (name, count, app, id, Tree::empty())
    });
    for held in [false, true] {
        println!("forty of a kind, held by a hand: {held}");
        let mut times = kinds.map(|_| Vec::new());
        // One frame of each in turn, so that whatever else the machine does falls on them all.
        for frame in 0..WARM_UP + FRAMES / 2 {
            for ((_, count, app, id, tree), times) in faces.iter_mut().zip(&mut times) {
                drive(app, *id, *count, held, frame);
                let viewed = view(app, *id, tree, &mut renderer);
                if frame >= WARM_UP {
                    times.push(viewed);
                }
            }
        }
        for ((name, ..), times) in faces.iter().zip(&mut times) {
            println!("  {name:14} {}", summary(times));
        }
        // Every look a face of pads takes at what the engine reports: ten a pad, five for each argument.
        let (_, _, app, ..) = &faces[3];
        let fields: Vec<_> = app.snapshot.automation.iter().map(|v| &v.field).collect();
        let mut looks: Vec<_> = (0..FRAMES)
            .map(|_| {
                let started = Instant::now();
                for field in fields.iter().flat_map(|field| [field; 5]) {
                    std::hint::black_box(crate::parameter_gesture::automation_state(app, field));
                }
                started.elapsed().as_secs_f64() * 1e6
            })
            .collect();
        println!("  pads' look-ups {}", summary(&mut looks));
    }
}
