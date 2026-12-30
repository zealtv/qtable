//! Unattended chain captures through ordinary app actions, without desktop input.
use super::*;
use qtable_engine::model::{ChainGap, NewDevice, TrackId};

pub(crate) fn capture(app: &mut App) {
    let Ok(mode) = std::env::var("QTABLE_CAPTURE_CHAIN") else {
        return;
    };
    let Some(track) = shown_track(app) else {
        return;
    };
    if matches!(mode.as_str(), "drag-monitor" | "drag-monitor-drop") {
        crate::sidebar::show(app, crate::sidebar::ColumnView::Browser);
        capture_particles(app, track, "drift-open");
        // Playback keeps the capture phases on the ordinary 33 ms tick, rather than idle's 250 ms.
        let _ = crate::update::update(app, Message::Play);
        return;
    }
    if matches!(mode.as_str(), "drag-right" | "drag-right-drop") {
        // A Surface in a wide chain, so the Monitor is held in the empty area right of it.
        crate::sidebar::show(app, crate::sidebar::ColumnView::Browser);
        crate::edit_actions::run_edit(
            app,
            Command::Edit(ProjectEdit::AddDevice {
                track,
                kind: NewDevice::Surface,
                at: None,
            }),
        );
        reconcile(app);
        let _ = crate::update::update(app, Message::Play);
        return;
    }
    if matches!(mode.as_str(), "order-drag" | "order-drop") {
        return capture_order(app, track, mode == "order-drop");
    }
    if let Some(view) = mode.strip_prefix("triggers") {
        return capture_triggers(app, track, view);
    }
    if let Some(view) = mode.strip_prefix("monitor-") {
        return capture_monitor(app, track, view);
    }
    if let Some(view) = mode.strip_prefix("particles-") {
        return capture_particles(app, track, view);
    }
    if let Some(view) = mode.strip_prefix("boxes") {
        return capture_path_variables(app, track, view);
    }
    if let Some(view) = mode.strip_prefix("track-preset") {
        return capture_argument_variables(app, track, view);
    }
    if let Some(view) = mode.strip_prefix("shared") {
        return capture_shared(app, track, view);
    }
    if let Some(view) = mode.strip_prefix("reorder") {
        return capture_reorder(app, track, view);
    }
    if mode.starts_with("face") {
        return capture_face(app, track, &mode);
    }
    if let Some(kind) = mode.strip_prefix("args-") {
        return capture_args(app, track, kind);
    }
    if let Some(device) = mode
        .strip_prefix("select-entry-")
        .and_then(|n| n.parse::<usize>().ok())
        .and_then(|n| Some((n, app.project().track(track)?.devices.first()?.id)))
    {
        let keys = surface_face::surface_keys(app, device.1);
        if let Some(key) = keys.get(device.0) {
            let _ = surface_face::update(app, surface_face::Action::Select(device.1, key.clone()));
        }
        return;
    }
    while app.project().track(track).unwrap().devices.len() < 2 {
        crate::edit_actions::run_edit(
            app,
            Command::Edit(ProjectEdit::AddDevice {
                track,
                kind: NewDevice::Surface,
                at: None,
            }),
        );
    }
    reconcile(app);
    let devices: Vec<_> = app
        .project()
        .track(track)
        .unwrap()
        .devices
        .iter()
        .map(|d| d.id)
        .collect();
    let _ = update(app, Action::Select(devices[0]));
    let _ = update(app, Action::Toggle(devices[1]));
    if mode == "focus-activator" {
        // Focus the first device's Activator, as a click on it would.
        let _ = crate::update::update(
            app,
            Message::ControlFocused(crate::drafts::ControlId::action(
                View::Track,
                "device-on",
                crate::control_focus::ControlOwner::Device(devices[0]),
            )),
        );
    } else if mode == "menu" {
        let _ = update(app, Action::Menu(devices[0], Point::new(70.0, 450.0)));
    } else if mode == "drag" {
        let _ = update(app, Action::Begin(devices[1], Point::ORIGIN));
        drag_cursor(app, Point::new(10.0, 0.0));
        let _ = update(app, Action::Over(Some(ChainGap::Before(devices[0]))));
    }
}

/// Hold an illustrative insertion marker after native window activation events.
pub(crate) fn hold_drag(app: &mut App) {
    let mode = std::env::var("QTABLE_CAPTURE_CHAIN");
    if matches!(mode.as_deref(), Ok("drag-monitor" | "drag-monitor-drop")) {
        capture_monitor_drag(app, mode.as_deref() == Ok("drag-monitor-drop"));
        return;
    }
    if matches!(mode.as_deref(), Ok("drag-right" | "drag-right-drop")) {
        capture_monitor_drag_right(app, mode.as_deref() == Ok("drag-right-drop"));
        return;
    }
    if mode.as_deref() == Ok("reorder") {
        hold_reorder(app);
        return;
    }
    if mode.as_deref() == Ok("order-drag") {
        hold_order_drag(app);
        return;
    }
    if mode.as_deref() != Ok("drag") {
        return;
    }
    let Some(track) = shown_track(app).and_then(|id| app.project().track(id)) else {
        return;
    };
    if track.devices.len() >= 2 {
        app.device_chain.drag = Some(Drag {
            device: track.devices[1].id,
            origin: Point::ORIGIN,
            moved: true,
            over: Some(ChainGap::Before(track.devices[0].id)),
        });
    }
}

/// `order-drag` and `order-drop`: the case asked for on 2026-12-19, watching what Particles
/// sends and not the Surface. Particles goes before the shown track's Surface and an expanded
/// Monitor after both. `order-drag` then holds the Monitor over the gap before the Surface
/// (`hold_order_drag`); `order-drop` moves it there and pins its Info View text. Both play.
fn capture_order(app: &mut App, track: TrackId, drop: bool) {
    capture_particles(app, track, "drift-open");
    let first_of = |app: &App, kind: fn(&qtable_engine::model::DeviceKind) -> bool| {
        app.project()
            .track(track)
            .and_then(|t| t.devices.iter().find(|d| kind(&d.kind)))
            .map(|d| d.id)
    };
    use qtable_engine::model::DeviceKind;
    let surface = app.project().track(track).and_then(|t| {
        t.surfaces(&app.project().definitions)
            .next()
            .map(|view| view.device.id)
    });
    let (Some(particles), Some(target)) = (
        first_of(app, |k| matches!(k, DeviceKind::Particles(_))),
        surface,
    ) else {
        return;
    };
    crate::edit_actions::run_edit(
        app,
        Command::Edit(ProjectEdit::MoveDevice {
            device: particles,
            before: Some(target),
        }),
    );
    crate::edit_actions::run_edit(
        app,
        Command::Edit(ProjectEdit::AddDevice {
            track,
            kind: NewDevice::Monitor,
            at: Some(ChainGap::End),
        }),
    );
    let Some(monitor) = first_of(app, |k| matches!(k, DeviceKind::Monitor(_))) else {
        return;
    };
    // The Surface folded, so the whole chain fits beside the open Particles and Monitor.
    for (device, expanded) in [(monitor, true), (target, false)] {
        crate::edit_actions::run_edit(
            app,
            Command::Edit(ProjectEdit::SetDeviceExpanded { device, expanded }),
        );
    }
    if drop {
        crate::edit_actions::run_edit(
            app,
            Command::Edit(ProjectEdit::MoveDevice {
                device: monitor,
                before: Some(target),
            }),
        );
        app.chrome.info_open = true;
        app.info.show(
            crate::info::Id::MonitorShows,
            crate::info::Subject::Monitor(monitor),
        );
    }
    reconcile(app);
}

/// Hold the shown track's Monitor over the gap before the device left of it, its bar showing.
fn hold_order_drag(app: &mut App) {
    let Some(track) = shown_track(app).and_then(|id| app.project().track(id)) else {
        return;
    };
    let Some(at) = track
        .devices
        .iter()
        .position(|d| matches!(d.kind, qtable_engine::model::DeviceKind::Monitor(_)))
        .filter(|at| *at > 0)
    else {
        return;
    };
    app.device_chain.drag = Some(Drag {
        device: track.devices[at].id,
        origin: Point::ORIGIN,
        moved: true,
        over: Some(ChainGap::Before(track.devices[at - 1].id)),
    });
}

/// Replay a Browser Monitor drag over a narrow chain's right edge. Redraws drive the real
/// edge-scroll widget; the optional release uses the refreshed hit map and ordinary load.
fn capture_monitor_drag(app: &mut App, drop: bool) {
    const START: u64 = 20;
    const DROP: u64 = 70;
    if app.tick_count < START || (drop && app.tick_count > DROP) {
        return;
    }
    let size = crate::capture::window_size().unwrap_or(iced::Size::new(1024.0, 768.0));
    if app.device_drag.is_none() {
        app.cursor = Point::ORIGIN;
        crate::browser::capture_press(app, NewDevice::Monitor);
    }
    let at = Point::new(size.width - 18.0, size.height - 100.0);
    app.cursor = at;
    crate::browser::cursor(app, at);
    if app.tick_count == DROP {
        eprintln!(
            "capture: Monitor drag at {:?}, offset {:?}, state {:?}, chain hits {:?}",
            at,
            app.device_chain.scroll_offset.get(),
            app.device_drag
                .as_ref()
                .map(|drag| (drag.moved, drag.over, drag.refused.clone())),
            app.browser.geometry.borrow().get("chain")
        );
    }
    if drop && app.tick_count == DROP {
        // The capture drops a device: no task.
        let _ = crate::browser::update(app, crate::browser::Action::Release);
        eprintln!(
            "capture: devices after release {:?}",
            shown_track(app)
                .and_then(|id| app.project().track(id))
                .map(|track| track
                    .devices
                    .iter()
                    .map(|device| device.name.as_str())
                    .collect::<Vec<_>>())
        );
    }
}

/// `drag-right` holds a Browser Monitor far right of the chain's last device, in the empty area
/// the drop covers; `drag-right-drop` then releases it, appending the Monitor.
fn capture_monitor_drag_right(app: &mut App, drop: bool) {
    const START: u64 = 20;
    const DROP: u64 = 70;
    if app.tick_count < START || (drop && app.tick_count > DROP) {
        return;
    }
    let size = crate::capture::window_size().unwrap_or(iced::Size::new(1024.0, 768.0));
    if app.device_drag.is_none() {
        app.cursor = Point::ORIGIN;
        crate::browser::capture_press(app, NewDevice::Monitor);
    }
    let at = Point::new(size.width - 200.0, size.height - 200.0);
    app.cursor = at;
    crate::browser::cursor(app, at);
    if drop && app.tick_count == DROP {
        let _ = crate::browser::update(app, crate::browser::Action::Release);
        eprintln!(
            "capture: devices after release {:?}",
            shown_track(app)
                .and_then(|id| app.project().track(id))
                .map(|track| track
                    .devices
                    .iter()
                    .map(|device| device.name.as_str())
                    .collect::<Vec<_>>())
        );
    }
}

/// `face-event` or `face-parameter`: two parameters (one value moved) beside migrated events.
/// `face-bool-off` / `face-bool-on` add both Bool states and select the named one.
fn capture_face(app: &mut App, track: TrackId, mode: &str) {
    use super::surface_face::{self, Action as Face};
    use qtable_engine::edit::DefinitionEdit;
    use qtable_engine::model::{FieldType, OscAddress};
    let Some(device) = app
        .project()
        .track(track)
        .and_then(|t| t.devices.first())
        .map(|d| d.id)
    else {
        return;
    };
    for (path, name, kind) in [
        ("/opacity", "Opacity", FieldType::Float),
        ("/speed", "", FieldType::Int),
    ] {
        let _ = surface_face::update(app, Face::Add(device, true));
        let key = surface_face::surface_keys(app, device).pop().unwrap();
        for edit in [
            DefinitionEdit::SetEntryPath {
                key: key.clone(),
                path: OscAddress::Relative(path.into()),
            },
            DefinitionEdit::SetName {
                key: key.clone(),
                name: name.into(),
            },
            DefinitionEdit::SetFieldType {
                field: qtable_engine::model::FieldKey("f1".into()),
                entry: key.clone(),
                value_type: kind,
            },
        ] {
            let edit = ProjectEdit::edit_definition_of(app.project(), device, edit).unwrap();
            crate::edit_actions::run_edit(app, Command::Edit(edit));
        }
        if kind == FieldType::Float {
            crate::edit_actions::run_edit(
                app,
                Command::Edit(ProjectEdit::set_value(
                    qtable_engine::model::ParameterRef {
                        track,
                        device: qtable_engine::model::DeviceRef::Chain(device),
                        key: qtable_engine::model::ParameterKey(key.0),
                    },
                    0.62,
                )),
            );
        }
    }
    if mode.starts_with("face-bool-") {
        for (name, on) in [("Bool Off", false), ("Bool On", true)] {
            let _ = surface_face::update(app, Face::Add(device, true));
            let key = surface_face::surface_keys(app, device).pop().unwrap();
            let _ = surface_face::update(
                app,
                Face::Definition(
                    device,
                    DefinitionEdit::SetFieldType {
                        entry: key.clone(),
                        field: qtable_engine::model::FieldKey("f1".into()),
                        value_type: FieldType::Bool,
                    },
                ),
            );
            let rename = DefinitionEdit::SetName {
                key: key.clone(),
                name: name.into(),
            };
            let rename = ProjectEdit::edit_definition_of(app.project(), device, rename).unwrap();
            crate::edit_actions::run_edit(app, Command::Edit(rename));
            if on {
                crate::edit_actions::run_edit(
                    app,
                    Command::Edit(ProjectEdit::set_value(
                        qtable_engine::model::ParameterRef {
                            track,
                            device: qtable_engine::model::DeviceRef::Chain(device),
                            key: qtable_engine::model::ParameterKey(key.0),
                        },
                        1.0,
                    )),
                );
            }
        }
    }
    if matches!(mode, "face-expanded" | "face-collapsed" | "face-dial") {
        let key = surface_face::surface_keys(app, device).pop().unwrap();
        for edit in [
            DefinitionEdit::SetFieldControl {
                entry: key.clone(),
                field: qtable_engine::model::FieldKey("f1".into()),
                control: qtable_engine::model::Control::NumberBox,
            },
            DefinitionEdit::AddField {
                entry: key.clone(),
                value_type: FieldType::Bool,
            },
            DefinitionEdit::AddField {
                entry: key.clone(),
                value_type: FieldType::String,
            },
        ] {
            let _ = surface_face::update(app, Face::Definition(device, edit));
        }
        if mode == "face-dial" {
            let _ = surface_face::update(app, Face::Add(device, true));
            let key = surface_face::surface_keys(app, device).pop().unwrap();
            for edit in [
                DefinitionEdit::SetName {
                    key: key.clone(),
                    name: "Point".into(),
                },
                DefinitionEdit::AddField {
                    entry: key.clone(),
                    value_type: FieldType::Int,
                },
            ] {
                let _ = surface_face::update(app, Face::Definition(device, edit));
            }
            for (field, name, value) in [("f1", "X", 0.25), ("f2", "Y", 1.0)] {
                for edit in [
                    DefinitionEdit::SetFieldControl {
                        entry: key.clone(),
                        field: qtable_engine::model::FieldKey(field.into()),
                        control: qtable_engine::model::Control::Dial,
                    },
                    DefinitionEdit::SetFieldName {
                        entry: key.clone(),
                        field: qtable_engine::model::FieldKey(field.into()),
                        name: name.into(),
                    },
                ] {
                    let _ = surface_face::update(app, Face::Definition(device, edit));
                }
                let _ = surface_face::update(
                    app,
                    Face::Value(
                        surface_face::FaceField {
                            device,
                            entry: key.clone(),
                            field: qtable_engine::model::FieldKey(field.into()),
                            parameter: true,
                        },
                        value,
                        true,
                    ),
                );
            }
        }
        crate::edit_actions::run_edit(
            app,
            Command::Edit(ProjectEdit::SetDeviceExpanded {
                device,
                expanded: mode == "face-expanded",
            }),
        );
    }
    let keys = surface_face::surface_keys(app, device);
    let pick = match mode {
        "face-parameter" | "face-bool-off" => keys.len() - 2,
        "face-bool-on" => keys.len() - 1,
        _ => 0,
    };
    let _ = surface_face::update(app, Face::Select(device, keys[pick].clone()));
}

/// `args-<event|param>-<type>[-<control>][-ranged]`: a new entry on the track's first Surface
/// with one argument of that type and control, selected so the argument inspector shows it.
/// Ranges: `-ranged` switches an event's Range on; Slider and Dial arrive ranged anyway.
fn capture_args(app: &mut App, track: TrackId, kind: &str) {
    use super::surface_face::{self, Action as Face};
    use qtable_engine::edit::DefinitionEdit;
    use qtable_engine::model::{Control, FieldKey, FieldType};
    let Some(device) = app
        .project()
        .track(track)
        .and_then(|t| t.devices.first())
        .map(|d| d.id)
    else {
        return;
    };
    let parts: Vec<&str> = kind.split('-').collect();
    let parameter = parts.first() == Some(&"param");
    let keys = surface_face::surface_keys(app, device);
    // A parameter reuses the fixture's one-argument Opacity (entry 1), so the face keeps its width and
    // the inspector stays in the window; an event is added.
    let key = if parameter {
        keys[1].clone()
    } else {
        let _ = surface_face::update(app, Face::Add(device, false));
        // Events list before parameters, so the new entry isn't last: take the one that wasn't there.
        surface_face::surface_keys(app, device)
            .into_iter()
            .find(|k| !keys.contains(k))
            .unwrap()
    };
    // An event's new argument is f1; Opacity's one argument has its own key.
    let field = if parameter {
        surface_face::surface(app, device)
            .and_then(|(_, t)| surface_face::entry(t, &key))
            .and_then(|e| {
                surface_face::entry_fields(&e)
                    .first()
                    .map(|f| f.key.clone())
            })
            .unwrap_or_else(|| FieldKey("f1".into()))
    } else {
        FieldKey("f1".into())
    };
    let value_type = match parts.get(1).copied() {
        Some("int") => FieldType::Int,
        Some("bool") => FieldType::Bool,
        Some("string") => FieldType::String,
        _ => FieldType::Float,
    };
    let mut edits = vec![];
    if !parameter {
        edits.push(DefinitionEdit::AddField {
            entry: key.clone(),
            value_type,
        });
    } else {
        edits.push(DefinitionEdit::SetFieldType {
            entry: key.clone(),
            field: field.clone(),
            value_type,
        });
    }
    let control = match parts.get(2).copied() {
        Some("slider") => Some(Control::Slider),
        Some("dial") => Some(Control::Dial),
        Some("enum") => Some(Control::Enum),
        Some("toggle") => Some(Control::Toggle),
        Some("number") => Some(Control::NumberBox),
        _ => None,
    };
    if parts.last() == Some(&"ranged") {
        edits.push(DefinitionEdit::SetFieldRange {
            entry: key.clone(),
            field: field.clone(),
            range: value_type.default_range(),
        });
    }
    if let Some(control) = control {
        edits.push(DefinitionEdit::SetFieldControl {
            entry: key.clone(),
            field: field.clone(),
            control,
        });
    }
    for edit in edits {
        let _ = surface_face::update(app, Face::Definition(device, edit));
    }
    let _ = surface_face::update(app, Face::Select(device, key));
}

/// `QTABLE_CAPTURE_MONITOR_SECOND=off|clear`, on the Monitor capture: `QTABLE_CAPTURE_MONITOR_AT` ticks
/// (33 ms each, default 100) after launch, turns
/// the first Monitor's Device On off, or presses its Clear, through the ordinary action. The second
/// Monitor keeps reading, so one capture shows the first frozen (off) or counting again from the
/// clear (clear) beside the one that did not.
pub(crate) fn monitor_phase(app: &mut App) {
    let Ok(phase) = std::env::var("QTABLE_CAPTURE_MONITOR_SECOND") else {
        return;
    };
    let at: u64 = std::env::var("QTABLE_CAPTURE_MONITOR_AT")
        .ok()
        .and_then(|ticks| ticks.parse().ok())
        .unwrap_or(100);
    if app.tick_count != at {
        return;
    }
    let Some(track) = shown_track(app) else {
        return;
    };
    let Some(first) = app.project().track(track).and_then(|t| {
        t.devices
            .iter()
            .find(|d| matches!(d.kind, qtable_engine::model::DeviceKind::Monitor(_)))
            .map(|d| d.id)
    }) else {
        return;
    };
    match phase.as_str() {
        "off" => {
            crate::edit_actions::run_edit(
                app,
                Command::Edit(ProjectEdit::SetDevicesActive {
                    devices: vec![first],
                    active: false,
                }),
            );
        }
        "clear" => {
            let _ = monitor_face::update(app, monitor_face::Action::Clear(first));
        }
        _ => {}
    }
}

/// `QTABLE_CAPTURE_REVEAL=1`: at tick `QTABLE_CAPTURE_REVEAL_AT` (default 100) click the first row
/// that can reveal, through the ordinary action: the open meter popup's first row, else the first
/// row of the Monitor on the shown track. Run beside the same capture without the variable, the
/// pair shows a window before and after a reveal.
pub(crate) fn reveal_phase(app: &mut App) {
    if std::env::var_os("QTABLE_CAPTURE_REVEAL").is_none() {
        return;
    }
    let at: u64 = std::env::var("QTABLE_CAPTURE_REVEAL_AT")
        .ok()
        .and_then(|ticks| ticks.parse().ok())
        .unwrap_or(100);
    if app.tick_count != at {
        return;
    }
    let source = match &app.overlay {
        Some(crate::overlay::Overlay::MeterPopup(open)) => {
            crate::meter_popup::capture::first_reveal(app, open)
        }
        _ => shown_track(app)
            .and_then(|id| app.project().track(id))
            .and_then(|track| {
                track
                    .devices
                    .iter()
                    .filter(|d| matches!(d.kind, qtable_engine::model::DeviceKind::Monitor(_)))
                    .find_map(|d| {
                        let watch = app.monitors.get(d.id)?;
                        watch.feed.rows.iter().map(|row| row.source).find(|source| {
                            crate::source_name::Namer::for_strip(app.project(), track.id)
                                .exists(*source)
                        })
                    })
            }),
    };
    if let Some(source) = source {
        reveal_source(app, source);
    }
}

/// `monitor-table` or `monitor-log`: a Monitor expanded on the shown track (`QTABLE_CAPTURE_MONITOR_FILTER`
/// types nothing but stores that filter), with the transport playing and the first scene launched,
/// so the face has traffic to show.
/// `particles-<mode>` (drift, bounce, orbit, flock) adds a Particles device with that motion
/// chosen, folded; `particles-<mode>-open` leaves it expanded; `particles-templates`, `particles-templates-start` and `particles-templates-end` add
/// one expanded, that message's second argument chosen; `particles-bounds` moves the bounds first.
/// `particles-stream` (or `particles-stream-open`, the device left open) sets 64 points at `QTABLE_CAPTURE_STREAM_HZ` (default 25), adds an expanded
/// Monitor after it and plays the first scene, so the Monitor and the meters read a real stream.
fn capture_particles(app: &mut App, track: TrackId, view: &str) {
    use qtable_engine::model::{ParticleMotion, ParticleOutput, ParticleParameter};
    let open = view.ends_with("-open") && !view.starts_with("stream");
    let view = if open {
        view.trim_end_matches("-open")
    } else {
        view
    };
    crate::edit_actions::run_edit(
        app,
        Command::Edit(ProjectEdit::AddDevice {
            track,
            kind: NewDevice::Particles,
            at: None,
        }),
    );
    let Some(device) = app
        .project()
        .track(track)
        .and_then(|t| t.devices.iter().find(|d| d.particles().is_some()))
        .map(|d| d.id)
    else {
        return;
    };
    let set = |app: &mut App, parameter: ParticleParameter, value: f64| {
        crate::edit_actions::run_edit(
            app,
            Command::Edit(ProjectEdit::SetParameter {
                target: particles_face::reference(track, device, parameter).parameter,
                values: vec![(
                    particles_face::reference(track, device, parameter).field,
                    value,
                )],
            }),
        );
    };
    if view == "bounds" {
        let mut settings = app
            .project()
            .device(device)
            .and_then(|(_, d)| d.particles())
            .map(|p| p.settings.clone())
            .unwrap_or_default();
        settings.bounds.x_max = 1920.0;
        settings.bounds.y_max = 1080.0;
        settings.units = "px".into();
        crate::edit_actions::run_edit(
            app,
            Command::Edit(ProjectEdit::SetParticles { device, settings }),
        );
    }
    if let Some(motion) = ParticleMotion::ALL
        .into_iter()
        .find(|m| m.label().to_lowercase() == view)
    {
        let index = ParticleMotion::ALL
            .iter()
            .position(|m| *m == motion)
            .unwrap();
        set(app, ParticleParameter::Motion, index as f64);
        crate::edit_actions::run_edit(
            app,
            Command::Edit(ProjectEdit::SetDeviceExpanded {
                device,
                expanded: open,
            }),
        );
    }
    if let Some(template) = view.strip_prefix("templates") {
        crate::edit_actions::run_edit(
            app,
            Command::Edit(ProjectEdit::SetDeviceExpanded {
                device,
                expanded: true,
            }),
        );
        let output = match template {
            "-start" => ParticleOutput::Start,
            "-end" => ParticleOutput::End,
            _ => ParticleOutput::Update,
        };
        if output == ParticleOutput::Start {
            let _ = particles_face::update(
                app,
                particles_face::Action::Change(
                    device,
                    particles_face::change::Change::On(output, true),
                ),
            );
        }
        let part = particles_face::messages::Part::Argument(1);
        let choose = particles_face::Action::Choose(device, output, part);
        let _ = particles_face::update(app, choose);
    }
    if view.starts_with("stream") {
        monitor_face::inspection::prepare_capture(app, device);
        let hz = std::env::var("QTABLE_CAPTURE_STREAM_HZ")
            .ok()
            .and_then(|hz| hz.parse::<f64>().ok())
            .unwrap_or(25.0);
        set(app, ParticleParameter::Count, 64.0);
        set(app, ParticleParameter::Rate, hz);
        // Folded, so the Monitor after it shows in the Detail View; `stream-open` keeps it open
        // to show its editor.
        crate::edit_actions::run_edit(
            app,
            Command::Edit(ProjectEdit::SetDeviceExpanded {
                device,
                expanded: view == "stream-open",
            }),
        );
        capture_monitor(app, track, "table");
    }
    // `QTABLE_CAPTURE_PARTICLES_PLAY=1` plays the transport, so the points move (the stream
    // capture plays already).
    if !view.starts_with("stream") && std::env::var_os("QTABLE_CAPTURE_PARTICLES_PLAY").is_some() {
        let _ = crate::update::update(app, Message::Play);
    }
    let _ = update(app, Action::Select(device));
}

/// `QTABLE_CAPTURE_PARTICLES_PHASE=held|muted|off|cleared|reopen`, on a Particles capture that plays:
/// `QTABLE_CAPTURE_PARTICLES_AT` ticks (33 ms each, default 90) after launch, stops the transport (held),
/// turns the track's Activator off (muted) or the device off (off), or turns Clear on (cleared), through
/// the ordinary edit. `reopen` stops the transport, selects the next track, and 45 ticks later selects
/// the first again: a face opened while stopped, showing its points held.
pub(crate) fn particles_phase(app: &mut App) {
    use qtable_engine::model::ParticleParameter;
    let Ok(phase) = std::env::var("QTABLE_CAPTURE_PARTICLES_PHASE") else {
        return;
    };
    let at: u64 = std::env::var("QTABLE_CAPTURE_PARTICLES_AT")
        .ok()
        .and_then(|ticks| ticks.parse().ok())
        .unwrap_or(90);
    // The track that holds the device, wherever the selection is now.
    let Some((track, device)) = app.project().tracks.iter().find_map(|t| {
        t.devices
            .iter()
            .find(|d| d.particles().is_some())
            .map(|d| (t.id, d.id))
    }) else {
        return;
    };
    if phase == "reopen" && app.tick_count == at + 45 {
        app.selection.anchor = Some(track);
        return;
    }
    if app.tick_count != at {
        return;
    }
    match phase.as_str() {
        "held" => {
            let _ = crate::update::update(app, Message::Stop);
        }
        "muted" => {
            crate::edit_actions::run_edit(
                app,
                Command::Edit(ProjectEdit::SetActive {
                    strips: vec![track],
                    active: false,
                }),
            );
        }
        "off" => {
            crate::edit_actions::run_edit(
                app,
                Command::Edit(ProjectEdit::SetDevicesActive {
                    devices: vec![device],
                    active: false,
                }),
            );
        }
        "cleared" => {
            crate::edit_actions::run_edit(
                app,
                Command::Edit(ProjectEdit::SetParameter {
                    target: particles_face::reference(track, device, ParticleParameter::Clear)
                        .parameter,
                    values: vec![(
                        particles_face::reference(track, device, ParticleParameter::Clear).field,
                        1.0,
                    )],
                }),
            );
        }
        "reopen" => {
            let _ = crate::update::update(app, Message::Stop);
            if let Some(other) = app
                .project()
                .tracks
                .iter()
                .map(|t| t.id)
                .find(|t| *t != track)
            {
                app.selection.anchor = Some(other);
            }
        }
        _ => {}
    }
}

fn capture_monitor(app: &mut App, track: TrackId, view: &str) {
    use qtable_engine::model::{DeviceKind, MonitorDevice, MonitorView};
    crate::edit_actions::run_edit(
        app,
        Command::Edit(ProjectEdit::AddDevice {
            track,
            kind: NewDevice::Monitor,
            at: None,
        }),
    );
    let Some(device) = app
        .project()
        .track(track)
        .and_then(|t| {
            t.devices
                .iter()
                .find(|d| matches!(d.kind, DeviceKind::Monitor(_)))
        })
        .map(|d| d.id)
    else {
        return;
    };
    crate::edit_actions::run_edit(
        app,
        Command::Edit(ProjectEdit::SetDeviceExpanded {
            device,
            expanded: true,
        }),
    );
    crate::edit_actions::run_edit(
        app,
        Command::Edit(ProjectEdit::SetMonitor {
            device,
            settings: MonitorDevice {
                view: if view == "log" {
                    MonitorView::Log
                } else {
                    MonitorView::Table
                },
                filter: std::env::var("QTABLE_CAPTURE_MONITOR_FILTER").unwrap_or_default(),
                paused: false,
            },
        }),
    );
    if std::env::var_os("QTABLE_CAPTURE_MONITOR_SECOND").is_some() {
        // A second Monitor that keeps reading, to compare the first with.
        crate::edit_actions::run_edit(
            app,
            Command::Edit(ProjectEdit::AddDevice {
                track,
                kind: NewDevice::Monitor,
                at: None,
            }),
        );
        if let Some(second) = app.project().track(track).and_then(|t| {
            t.devices
                .iter()
                .rev()
                .find(|d| matches!(d.kind, qtable_engine::model::DeviceKind::Monitor(_)))
                .map(|d| d.id)
        }) {
            crate::edit_actions::run_edit(
                app,
                Command::Edit(ProjectEdit::SetDeviceExpanded {
                    device: second,
                    expanded: true,
                }),
            );
        }
    }
    reconcile(app);
    let _ = crate::update::update(app, Message::Play);
    if let Some(scene) = app.project().scenes.first().map(|scene| scene.id) {
        let _ = crate::update::update(app, Message::Grid(crate::grid::Action::LaunchScene(scene)));
    }
}

/// `QTABLE_CAPTURE_CHAIN=shared` (the Surface editor header over a definition three Surfaces use),
/// `shared-edit` (after an entry is added, with the notice), `shared-menu` (the Surface menu) or
/// `shared-choice` (its Use Definition… list). The first Surface on the shown track is a
/// "Video sampler" with an event and two parameters; a second Surface on the same track uses it
/// too, and so does one on the second track. A third Surface holds a definition of its own, "Lights".
fn capture_shared(app: &mut App, track: TrackId, view: &str) {
    use super::surface_face::{self, Action as Face};
    use qtable_engine::edit::{DefinitionEdit, SurfaceEdit};
    use qtable_engine::model::OscAddress;
    let add_surface = |app: &mut App, track: TrackId| {
        crate::edit_actions::run_edit(
            app,
            Command::Edit(ProjectEdit::AddDevice {
                track,
                kind: NewDevice::Surface,
                at: None,
            }),
        );
        reconcile(app);
        app.project()
            .track(track)
            .unwrap()
            .devices
            .last()
            .unwrap()
            .id
    };
    let first = add_surface(app, track);
    let name = |app: &mut App, device, name: &str| {
        let edit = ProjectEdit::edit_definition_of(
            app.project(),
            device,
            DefinitionEdit::Rename(name.into()),
        )
        .unwrap();
        crate::edit_actions::run_edit(app, Command::Edit(edit));
    };
    name(app, first, "Video sampler");
    for (parameter, path, label) in [
        (false, "/cue", "Cue"),
        (true, "/opacity", "Opacity"),
        (true, "/speed", "Speed"),
    ] {
        let _ = surface_face::update(app, Face::Add(first, parameter));
        let key = surface_face::surface_keys(app, first).pop().unwrap();
        for edit in [
            DefinitionEdit::SetEntryPath {
                key: key.clone(),
                path: OscAddress::Relative(path.into()),
            },
            DefinitionEdit::SetName {
                key,
                name: label.into(),
            },
        ] {
            let edit = ProjectEdit::edit_definition_of(app.project(), first, edit).unwrap();
            crate::edit_actions::run_edit(app, Command::Edit(edit));
        }
    }
    // A second Surface on this track and one on the second track, each pointed at the first's
    // definition (Use Definition…), so three Surfaces share it.
    let sharers = [Some(track), app.project().tracks.get(1).map(|t| t.id)];
    for sharer in sharers.into_iter().flatten() {
        let device = add_surface(app, sharer);
        if let Some(definition) = surface_face::shared::definition_of(app, first) {
            crate::edit_actions::run_edit(
                app,
                Command::Edit(ProjectEdit::EditSurface {
                    device,
                    edit: SurfaceEdit::UseDefinition(definition),
                }),
            );
        }
    }
    let lights = add_surface(app, track);
    name(app, lights, "Lights");
    reconcile(app);
    let devices: Vec<_> = app
        .project()
        .track(track)
        .unwrap()
        .devices
        .iter()
        .map(|d| d.id)
        .collect();
    let copy = devices
        .iter()
        .position(|d| *d == first)
        .and_then(|at| devices.get(at + 1))
        .copied()
        .unwrap_or(first);
    let _ = update(app, Action::Select(first));
    if let Some(key) = surface_face::surface_keys(app, first).get(1).cloned() {
        surface_face::select_entry(app, first, key);
    }
    match view {
        "-edit" => {
            let _ = surface_face::update(app, Face::Add(first, false));
        }
        "-quiet" => {
            let _ = surface_face::update(app, Face::SendAtPlay(first, false));
        }
        "-menu" => {
            let _ = update(app, Action::Menu(copy, Point::new(520.0, 380.0)));
        }
        "-choice" => {
            let _ = update(app, Action::Menu(copy, Point::new(520.0, 380.0)));
            let _ = surface_face::update(app, Face::ChooseDefinition(copy));
        }
        _ => {}
    }
}

/// The shipped AbletonOSC Track preset on `track` (`shipped_preset`).
pub(super) fn track_preset(app: &mut App, track: TrackId) -> DeviceId {
    shipped_preset(app, track, "Track")
}

/// The shipped AbletonOSC preset called `name`, as `shipped_in` loads it.
pub(super) fn shipped_preset(app: &mut App, track: TrackId, name: &str) -> DeviceId {
    shipped_in(app, track, ("AbletonOSC", name))
}

/// The shipped preset at `folder` and `name`, loaded on `track` as the Browser loads it, its Output then
/// turned away from the receiver it is for.
pub(crate) fn shipped_in(app: &mut App, track: TrackId, (folder, name): (&str, &str)) -> DeviceId {
    let library = qtable_engine::library::scan(None);
    let shipped = library
        .devices
        .iter()
        .flat_map(|(_, folder)| &folder.folders);
    let preset = shipped
        .filter(|shipped| shipped.name == folder)
        .flat_map(|folder| &folder.presets)
        .find(|preset| preset.name == name)
        .expect("it ships");
    let edit = ProjectEdit::LoadPreset {
        track,
        preset: Box::new(preset.read().expect("it reads")),
        at: None,
    };
    crate::edit_actions::run_edit(app, Command::Edit(edit));
    crate::capture::turn_from_receivers(app);
    reconcile(app);
    let device = app.project().track(track).unwrap().devices.last().unwrap();
    device.id
}

/// Gives every argument of `device` a control of its own again and deletes its variables, so what
/// links them starts from the same place whether or not the preset ships linked.
pub(super) fn unlink_arguments(app: &mut App, device: DeviceId) {
    use super::surface_face::{self, Action as Face};
    use qtable_engine::edit::{DefinitionEdit, SurfaceEdit};
    let (_, surface) = surface_face::surface(app, device).expect("a Surface");
    let events = surface.events().iter().map(|e| (&e.key, &e.fields));
    let entries = events.chain(surface.parameters().iter().map(|p| (&p.key, &p.fields)));
    let linked: Vec<_> = entries
        .flat_map(|(key, fields)| fields.iter().map(move |f| (key, f)))
        .filter(|(_, f)| !f.has_control())
        .map(|(entry, f)| DefinitionEdit::SetFieldControl {
            entry: entry.clone(),
            field: f.key.clone(),
            control: f.control,
        })
        .collect();
    let variables: Vec<_> = surface.variables().iter().map(|v| v.key.clone()).collect();
    for edit in linked {
        let _ = surface_face::update(app, Face::Definition(device, edit));
    }
    for key in variables {
        let edit = ProjectEdit::EditSurface {
            device,
            edit: SurfaceEdit::RemoveVariable(key),
        };
        crate::edit_actions::run_edit(app, Command::Edit(edit));
    }
}

/// What choosing Variable in the Control menu of the argument `field` of `entry` does, with the
/// entry's editor open.
pub(super) fn choose_variable(
    app: &mut App,
    device: DeviceId,
    entry: &qtable_engine::model::EntryKey,
    field: &str,
) {
    use super::surface_face::{self, Action as Face};
    use qtable_engine::edit::DefinitionEdit;
    let _ = surface_face::update(app, Face::Select(device, entry.clone()));
    let field = qtable_engine::model::FieldKey(field.to_owned());
    let _ = surface_face::update(
        app,
        Face::SelectPart(device, surface_face::display::Part::Argument(field.clone())),
    );
    let Some((_, surface)) = surface_face::surface(app, device) else {
        return;
    };
    let events = surface.events().iter().map(|e| (&e.key, &e.fields));
    let mut entries = events.chain(surface.parameters().iter().map(|p| (&p.key, &p.fields)));
    let argument = entries
        .find(|(key, _)| *key == entry)
        .and_then(|(_, fields)| fields.iter().find(|f| f.key == field))
        .expect("the entry has the argument");
    let edit = DefinitionEdit::SetFieldVariable {
        entry: entry.clone(),
        field,
        variable: surface_face::definitions::variable_for(app, device, argument),
    };
    let _ = surface_face::update(app, Face::Definition(device, edit));
}

/// `QTABLE_CAPTURE_CHAIN=track-preset[-one|-linked|-editor|-shared|-hit]`: the shipped AbletonOSC
/// Track preset on the shown track, as it ships, or with Variable chosen for the Track argument of
/// Volume (`-one`) or of all eight entries, one by one: collapsed (`-linked`); expanded on
/// Volume's Track (`-editor`), with a second Surface sharing the definition too (`-shared`); or a
/// clip on it with three hits of Stop Clips, the second pinned to track 3 and selected (`-hit`).
fn capture_argument_variables(app: &mut App, track: TrackId, view: &str) {
    use super::surface_face::{self, Action as Face};
    use crate::inspector::event_editor::{self, ClipKey};
    use qtable_engine::edit::{NewSurface, PlacedDefinition};
    use qtable_engine::model::{BeatTime, EntryKey, EventRef};
    let device = track_preset(app, track);
    let _ = update(app, Action::Select(device));
    let expand = |app: &mut App, expanded| {
        let edit = ProjectEdit::SetDeviceExpanded { device, expanded };
        crate::edit_actions::run_edit(app, Command::Edit(edit));
    };
    if view.is_empty() {
        return expand(app, false);
    }
    expand(app, true);
    unlink_arguments(app, device);
    let volume = EntryKey("volume".into());
    let entries = if view == "-one" {
        vec![volume.clone()]
    } else {
        surface_face::surface_keys(app, device)
    };
    for entry in entries {
        choose_variable(app, device, &entry, "track");
    }
    if view == "-shared" {
        let definition = surface_face::shared::definition_of(app, device).unwrap();
        let edit = ProjectEdit::PlaceSurfaces {
            definitions: vec![],
            surfaces: vec![NewSurface {
                track,
                definition: PlacedDefinition::Existing(definition),
                path: Default::default(),
                at: None,
            }],
        };
        crate::edit_actions::run_edit(app, Command::Edit(edit));
    }
    let _ = update(app, Action::Select(device));
    let _ = surface_face::update(app, Face::Select(device, volume));
    let first = qtable_engine::model::FieldKey("track".into());
    let _ = surface_face::update(
        app,
        Face::SelectPart(device, surface_face::display::Part::Argument(first)),
    );
    match view {
        "-linked" => expand(app, false),
        "-hit" => {
            expand(app, false);
            let length = BeatTime(3840);
            let edit = ProjectEdit::CreateClip {
                track,
                slot: 0,
                length,
            };
            crate::edit_actions::run_edit(app, Command::Edit(edit));
            let _ =
                crate::update::update(app, Message::Grid(crate::grid::Action::Select(track, 0)));
            event_editor::reconcile(app);
            let key = ClipKey {
                track,
                slot: 0,
                id: app.project().clip(track, 0).unwrap().id,
                epoch: app.clip_view.editor.epoch,
            };
            let event = EventRef {
                device,
                key: EntryKey("stop-clips".into()),
            };
            for beat in 0..3u64 {
                let add =
                    event_editor::Action::Add(key, BeatTime(beat * 960), event.clone().into());
                let add = crate::inspector::Message::Timeline(add);
                let _ = crate::update::update(app, Message::Inspector(add));
            }
            let variable = surface_face::surface(app, device)
                .and_then(|(_, view)| view.variables().first().map(|v| v.key.clone()))
                .unwrap();
            let pin = crate::inspector::Message::HitPath(
                track,
                0,
                vec![1],
                crate::inspector::hit_path::FieldRef {
                    place: 0,
                    device,
                    key: variable,
                },
                "3".into(),
            );
            let _ = crate::update::update(app, Message::Inspector(pin));
            let clip = app.project().clip(track, 0).unwrap().clone();
            app.clip_view.editor.select_hit(&clip, key, Some(1));
        }
        _ => {}
    }
}

/// `QTABLE_CAPTURE_CHAIN=boxes-<view>`: the path-variable test built on the shown track
/// of a new set through the editor's own actions, each what a click or a typed Return sends: a
/// Surface, + Event with its path typed as `/debug/id`, + Var, then (`-editor`) the variable named
/// `box`; then a clip with four hits on the event's lane, each pinned by its Variables field to 0, 1, 2
/// and 3. `-var` stops after + Var; `-editor` shows the entry editor on the variable; `-mixed`
/// then types its Values as `0..3, all, g1`, ranges and names mixed; `-hits`
/// selects all four hits, so the Variables field edits them together, with the Info View on the first
/// hit's Variables field; `-play` plays and launches the clip, which sends `/0/debug/id` …
/// `/3/debug/id` a beat apart to Main (127.0.0.1:9000).
fn capture_path_variables(app: &mut App, track: TrackId, view: &str) {
    use super::surface_face::{self, Action as Face};
    use crate::drafts::{DraftKey, SurfaceField};
    use crate::inspector::event_editor::{self, ClipKey, content};
    use qtable_engine::model::{BeatTime, EventRef, VariableKey};
    crate::edit_actions::run_edit(
        app,
        Command::Edit(ProjectEdit::AddDevice {
            track,
            kind: NewDevice::Surface,
            at: None,
        }),
    );
    reconcile(app);
    let device = app.project().track(track).unwrap().devices[0].id;
    let _ = update(app, Action::Select(device));
    let typed = |app: &mut App, field: SurfaceField, text: &str| {
        let key = DraftKey::Surface(device, field);
        let _ = surface_face::update(app, Face::Draft(key, text.into()));
        let _ = surface_face::update(app, Face::Submit(key));
    };
    let _ = surface_face::update(app, Face::Add(device, false));
    typed(app, SurfaceField::EntryPath, "/debug/id");
    let _ = surface_face::update(app, Face::AddVariable(device));
    if view == "-var" {
        return;
    }
    typed(app, SurfaceField::VariableName, "box");
    if view == "-editor" {
        return;
    }
    if view == "-mixed" {
        typed(app, SurfaceField::VariableValues, "0..3, all, g1");
        return;
    }
    crate::edit_actions::run_edit(
        app,
        Command::Edit(ProjectEdit::CreateClip {
            track,
            slot: 0,
            length: BeatTime(3840),
        }),
    );
    let _ = crate::update::update(app, Message::Grid(crate::grid::Action::Select(track, 0)));
    event_editor::reconcile(app);
    let clip_id = app.project().clip(track, 0).unwrap().id;
    let key = ClipKey {
        track,
        slot: 0,
        id: clip_id,
        epoch: app.clip_view.editor.epoch,
    };
    let event = EventRef {
        device,
        key: surface_face::surface_keys(app, device)[0].clone(),
    };
    let inspector = |app: &mut App, message| {
        let _ = crate::update::update(app, Message::Inspector(message));
    };
    for beat in 0..4u64 {
        inspector(
            app,
            crate::inspector::Message::Timeline(event_editor::Action::Add(
                key,
                BeatTime(beat * 960),
                event.clone().into(),
            )),
        );
    }
    // Renaming keeps the key `+ Var` gave it (`var`); the name is only what the face shows.
    let variable: VariableKey = surface_face::surface(app, device)
        .and_then(|(_, view)| view.variables().first().map(|v| v.key.clone()))
        .unwrap();
    for hit in 0..4usize {
        // What the hit row's Variables field sends when the box number is typed and Return pressed.
        inspector(
            app,
            crate::inspector::Message::HitPath(
                track,
                0,
                vec![hit],
                crate::inspector::hit_path::FieldRef {
                    place: 0,
                    device,
                    key: variable.clone(),
                },
                hit.to_string(),
            ),
        );
    }
    let clip = app.project().clip(track, 0).unwrap().clone();
    match view {
        "-hits" => {
            app.chrome.info_open = true;
            let items: Vec<_> = content::Selection::items(&clip)
                .into_iter()
                .filter(|(item, _)| matches!(item.lane, event_editor::lanes::Identity::Event(_)))
                .map(|(item, _)| item)
                .collect();
            let mut selection = content::Selection::time(
                key,
                BeatTime::ZERO..BeatTime(2880),
                vec![items[0].lane.clone()],
            );
            selection.picks = Some(items);
            selection.resolve(&clip);
            app.clip_view.editor.selected = None;
            app.clip_view.editor.content = Some(selection);
            app.info.show(
                crate::info::Id::HitPath,
                crate::info::Subject::Hit {
                    track,
                    slot: 0,
                    hits: vec![0, 1, 2, 3],
                    variable,
                },
            );
        }
        "-play" => {
            app.chrome.info_open = true;
            app.clip_view.editor.select_hit(&clip, key, Some(2));
            app.info.show(
                crate::info::Id::HitPath,
                crate::info::Subject::Hit {
                    track,
                    slot: 0,
                    hits: vec![2],
                    variable,
                },
            );
            let _ = crate::update::update(app, Message::Play);
            let _ = crate::update::update(
                app,
                Message::Grid(crate::grid::Action::LaunchClip(track, 0)),
            );
        }
        _ => {}
    }
}

/// `QTABLE_CAPTURE_CHAIN=reorder` (a drag in progress) or `reorder-drop` (after it): the Surface
/// drawn in the reorder mockup (accepted 2026-12-09): TILT's events `start` (a `folder` argument) and `stop` and parameters `gain`, `slope`,
/// `angle`, then BG's `start`, `stop`, `gain`, expanded on the shown track and shared by a Surface
/// on the second track. `angle` is dragged above TILT's `gain`; `-drop` releases it there.
fn capture_reorder(app: &mut App, track: TrackId, view: &str) {
    use super::reorder;
    use super::surface_face::{self, Action as Face};
    use qtable_engine::edit::{DefinitionEdit, SurfaceEdit};
    use qtable_engine::model::{DeviceRef, FieldType, OscAddress, ParameterKey, ParameterRef};
    let add_surface = |app: &mut App, track: TrackId| {
        crate::edit_actions::run_edit(
            app,
            Command::Edit(ProjectEdit::AddDevice {
                track,
                kind: NewDevice::Surface,
                at: None,
            }),
        );
        reconcile(app);
        app.project()
            .track(track)
            .unwrap()
            .devices
            .last()
            .unwrap()
            .id
    };
    let define = |app: &mut App, device, edit| {
        let edit = ProjectEdit::edit_definition_of(app.project(), device, edit).unwrap();
        crate::edit_actions::run_edit(app, Command::Edit(edit));
    };
    let first = add_surface(app, track);
    define(app, first, DefinitionEdit::Rename("bopOS".into()));
    let mut keys = std::collections::HashMap::new();
    for (parameter, path, value) in [
        (false, "/all/tilt/start", None),
        (false, "/all/tilt/stop", None),
        (true, "/all/tilt/gain", Some(0.37)),
        (true, "/all/tilt/slope", Some(0.19)),
        (true, "/all/tilt/angle", Some(0.55)),
        (false, "/all/bg/start", None),
        (false, "/all/bg/stop", None),
        (true, "/all/bg/gain", Some(1.0)),
    ] {
        let _ = surface_face::update(app, Face::Add(first, parameter));
        let before = surface_face::surface_keys(app, first);
        let key = if parameter {
            before.last().unwrap().clone()
        } else {
            let events = app.project().surface_view(first).unwrap().events().len();
            before[events - 1].clone()
        };
        define(
            app,
            first,
            DefinitionEdit::SetEntryPath {
                key: key.clone(),
                path: OscAddress::Absolute(path.into()),
            },
        );
        if path.ends_with("/start") {
            define(
                app,
                first,
                DefinitionEdit::AddField {
                    entry: key.clone(),
                    value_type: FieldType::String,
                },
            );
            let field = app
                .project()
                .surface_view(first)
                .unwrap()
                .events()
                .iter()
                .find(|e| e.key == key)
                .and_then(|e| e.fields.last())
                .map(|f| f.key.clone())
                .unwrap();
            define(
                app,
                first,
                DefinitionEdit::SetFieldName {
                    entry: key.clone(),
                    field,
                    name: "folder".into(),
                },
            );
        }
        if let Some(value) = value {
            let field = app
                .project()
                .surface_view(first)
                .unwrap()
                .parameters()
                .iter()
                .find(|p| p.key == key)
                .map(|p| p.fields[0].key.clone())
                .unwrap();
            crate::edit_actions::run_edit(
                app,
                Command::Edit(ProjectEdit::SetParameter {
                    target: ParameterRef {
                        track,
                        device: DeviceRef::Chain(first),
                        key: ParameterKey(key.0.clone()),
                    },
                    values: vec![(field, value)],
                }),
            );
        }
        keys.insert(path, key);
    }
    if app.project().tracks.len() < 2 {
        crate::edit_actions::run_edit(
            app,
            Command::Edit(ProjectEdit::AddTrack {
                name: "Seat 2".into(),
            }),
        );
    }
    if let Some(other) = app.project().tracks.get(1).map(|t| t.id)
        && let Some(definition) = surface_face::shared::definition_of(app, first)
    {
        let device = add_surface(app, other);
        crate::edit_actions::run_edit(
            app,
            Command::Edit(ProjectEdit::EditSurface {
                device,
                edit: SurfaceEdit::UseDefinition(definition),
            }),
        );
    }
    crate::edit_actions::run_edit(
        app,
        Command::Edit(ProjectEdit::SetDeviceExpanded {
            device: first,
            expanded: true,
        }),
    );
    reconcile(app);
    let _ = update(app, Action::Select(first));
    let angle = keys["/all/tilt/angle"].clone();
    let gain = keys["/all/tilt/gain"].clone();
    // The press on `angle`'s title strip, a pull past the threshold, and the landing above `gain`.
    app.cursor = Point::ORIGIN;
    let _ = surface_face::update(app, Face::Grab(first, angle));
    drag_cursor(app, Point::new(0.0, 40.0));
    let _ = surface_face::update(
        app,
        Face::ReorderOver(Some(reorder::Landing {
            beside: gain,
            after: false,
        })),
    );
    if view == "-drop" {
        let _ = surface_face::update(app, Face::ReorderDrop);
    }
}

/// Keep `reorder`'s drag held through the window's activation events, which end a drag.
fn hold_reorder(app: &mut App) {
    if app
        .device_chain
        .entry_drag
        .as_ref()
        .is_some_and(|drag| drag.over.is_some())
    {
        return;
    }
    let Some(track) = shown_track(app).and_then(|id| app.project().track(id)) else {
        return;
    };
    let held = |device: &qtable_engine::model::Device| {
        app.project().surface_view(device.id).is_some_and(|view| {
            view.parameters()
                .iter()
                .any(|p| p.path.text() == "/all/tilt/angle")
        })
    };
    let Some(device) = track.devices.iter().find(|d| held(d)).map(|d| d.id) else {
        return;
    };
    let Some(view) = app.project().surface_view(device) else {
        return;
    };
    let key = |path: &str| {
        view.parameters()
            .iter()
            .find(|p| p.path.text() == path)
            .map(|p| p.key.clone())
    };
    if let (Some(angle), Some(gain)) = (key("/all/tilt/angle"), key("/all/tilt/gain")) {
        let mut drag = super::reorder::Drag::held(device, angle);
        drag.over = Some(super::reorder::Landing {
            beside: gain,
            after: false,
        });
        app.device_chain.entry_drag = Some(drag);
    }
}

/// A Triggers device on the shown track (`QTABLE_CAPTURE_CHAIN=triggers…`), added as the Browser
/// adds one, holding four named cues and twelve rows of a fill under the device Path `/lx`, with a
/// key mapped to Blackout and a note to the third row, collapsed. `-expanded` expands it,
/// `-selected` also selects Blackout to type in place, and `-map` turns MIDI Map Mode on over the
/// collapsed face. `-range` adds a note range from C2 over the list, and `-range-map` shows it in
/// MIDI Map Mode, where the heading lights for it.
fn capture_triggers(app: &mut App, track: TrackId, view: &str) {
    use qtable_engine::edit::{MappingEdit, NewTriggerRow, TriggersEdit};
    use qtable_engine::model::{
        ControlRef, EventRef, KeyName, KeySource, MidiMessage, MidiSource, Source,
    };
    crate::edit_actions::run_edit(
        app,
        Command::Edit(ProjectEdit::AddDevice {
            track,
            kind: NewDevice::Triggers,
            at: None,
        }),
    );
    let Some(device) = app
        .project()
        .track(track)
        .and_then(|t| t.devices.iter().rev().find(|d| d.triggers().is_some()))
        .map(|d| d.id)
    else {
        return;
    };
    let mut rows = vec![
        NewTriggerRow {
            name: "House to half".into(),
            text: "/house 0.5".into(),
        },
        NewTriggerRow {
            name: "Blackout".into(),
            text: "abs /lx/blackout 1".into(),
        },
        // `-block` makes the third row a block of three lines, typed in place.
        NewTriggerRow::message(if view.starts_with("-block") {
            "/cue/go 14\n/log cue 14\n-- then the house lights"
        } else {
            "/cue/go 14"
        }),
        NewTriggerRow {
            name: "Reset all".into(),
            text: "abs /all/reset".into(),
        },
    ];
    rows.extend((0..12).map(|n| NewTriggerRow::message(format!("/{n}/debug/id"))));
    for edit in [
        TriggersEdit::SetPath("/lx".into()),
        TriggersEdit::Add { before: None, rows },
    ] {
        crate::edit_actions::run_edit(
            app,
            Command::Edit(ProjectEdit::EditTriggers { device, edit }),
        );
    }
    let keys: Vec<_> = app
        .project()
        .device(device)
        .and_then(|(_, d)| d.triggers())
        .map(|list| list.entries.iter().map(|r| r.key.clone()).collect())
        .unwrap_or_default();
    let control = |at: usize| ControlRef::Event {
        track,
        event: EventRef {
            device,
            key: keys[at].clone(),
        },
    };
    for (source, at) in [
        (
            Source::Key(KeySource {
                key: KeyName("b".into()),
            }),
            1,
        ),
        (
            Source::Midi(MidiSource {
                channel: 1,
                message: MidiMessage::Note(36),
            }),
            2,
        ),
    ] {
        crate::edit_actions::run_edit(
            app,
            Command::Edit(ProjectEdit::EditMapping(MappingEdit::Add {
                source,
                control: control(at),
                min: 0.0,
                max: 1.0,
            })),
        );
    }
    if view.starts_with("-range") {
        crate::edit_actions::run_edit(
            app,
            Command::Edit(ProjectEdit::EditMapping(MappingEdit::Add {
                source: Source::Midi(MidiSource {
                    channel: 1,
                    message: MidiMessage::Note(48),
                }),
                control: ControlRef::EventList { track, device },
                min: 0.0,
                max: 1.0,
            })),
        );
    }
    // The Browser adds a device expanded.
    crate::edit_actions::run_edit(
        app,
        Command::Edit(ProjectEdit::SetDeviceExpanded {
            device,
            expanded: view.starts_with("-expanded")
                || view == "-selected"
                || view.starts_with("-block"),
        }),
    );
    if view == "-selected" {
        let _ = triggers_face::update(app, triggers_face::Action::Grab(device, keys[1].clone()));
        app.device_chain.entry_drag = None;
    }
    if view.starts_with("-block") {
        let _ = triggers_face::update(app, triggers_face::Action::Grab(device, keys[2].clone()));
        app.device_chain.entry_drag = None;
    }
    if view == "-block-refused" {
        // A fill group typed into the block's second line: refused, that line outlined.
        let draft =
            crate::drafts::DraftKey::Triggers(device, crate::drafts::TriggersField::Message);
        let typed = "/cue/go 14\n/log cue {1..3}\n-- then the house lights".to_owned();
        let _ = triggers_face::update(app, triggers_face::Action::Draft(draft, typed));
        let _ = triggers_face::update(app, triggers_face::Action::Submit(draft));
    }
    if view == "-map" || view == "-range-map" {
        crate::map_mode::update(app, crate::map_mode::Action::Toggle);
    }
    reconcile(app);
}
