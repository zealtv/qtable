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
use super::*;
use crate::control_focus::View;
use crate::messages::Message;
use iced::advanced::widget::Tree;
use iced::advanced::{Layout, layout, mouse, renderer};
use iced::{Rectangle, Size};
use qtable_engine::engine::Engine;
use qtable_engine::model::{
    Control, DefinitionData, DefinitionId, Device, DeviceKind, EventDef, FieldKey, Project,
    SendMode, SurfaceDevice, UdpMode,
};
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
        let started = Instant::now();
        let device = app.project().device(id).unwrap().1;
        let mut widget = super::super::frame::device(app, device, View::Track);
        // One tree from frame to frame, as in the app: a text that hasn't changed is not shaped again.
        tree.diff(&widget);
        let limits = layout::Limits::new(Size::ZERO, DRAWN);
        let node = widget.as_widget_mut().layout(&mut tree, renderer, &limits);
        widget.as_widget().draw(
            &tree,
            renderer,
            &iced::Theme::Dark,
            &renderer::Style::default(),
            Layout::new(&node),
            mouse::Cursor::Unavailable,
            &Rectangle::with_size(DRAWN),
        );
        let viewed = started.elapsed();
        if frame >= WARM_UP {
            updates.push(updated.as_secs_f64() * 1e6);
            views.push(viewed.as_secs_f64() * 1e6);
        }
        iced::advanced::Renderer::reset(renderer, Rectangle::with_size(DRAWN));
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
