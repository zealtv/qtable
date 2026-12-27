//! What the pictures show: each main view of the window, in the states that draw a colour of their own.
use super::*;
use crate::completion::tests as typing;
use crate::context_menu::{MenuTarget, OpenMenu};
use crate::grid::Action as Grid;
use crate::inspector::{Message as Inspector, event_editor, lane_view};
use crate::overlay::Overlay;
use qtable_engine::scheduler::{AutomationState, AutomationValue, ClipPosition};

type Scene = (&'static str, fn() -> Window);

pub(super) const ALL: &[Scene] = &[
    ("session", session),
    ("session-playing", session_playing),
    ("session-blink-off", session_blink_off),
    ("session-groups", session_groups),
    ("session-group-folded", session_group_folded),
    ("session-group-narrow", session_group_narrow),
    ("session-scenes", session_scenes),
    ("session-clip-drag", session_clip_drag),
    ("session-scene-drag", session_scene_drag),
    ("session-hover", session_hover),
    ("session-rename", session_rename),
    ("main", main_column),
    ("output", || shown(boxes::output())),
    ("scene", || shown(boxes::scene())),
    ("clip-overview", || clip_tab(lane_view::EditorTab::Overview)),
    ("clip-events", || clip_tab(lane_view::EditorTab::Events)),
    ("clip-envelopes", || {
        clip_tab(lane_view::EditorTab::Envelopes)
    }),
    ("clip-segment-hover", clip_segment_hover),
    ("clip-playing", clip_playing),
    ("clip-region", clip_region),
    ("clip-lane-menu", clip_lane_menu),
    ("clip-hit", || shown(boxes::hit())),
    ("clip-point", || shown(boxes::point())),
    ("clip-unlinked", || clip_view("opacity-unlinked")),
    ("clip-no-lane", || clip_view("no-lane")),
    ("clip-chooser", || clip_view("device-chooser")),
    ("clip-draw", clip_draw),
    ("clip-messages", clip_messages),
    ("completion-top", || completion("/fade {")),
    ("completion-keys", || completion("/fade {surface.")),
    ("completion-word", || completion("/fade {ro")),
    ("completion-setter", || completion("surface.look =")),
    ("completion-two-surfaces", || {
        completed(typing::message_field(typing::layers), "/mix {surface.")
    }),
    ("completion-slot", || {
        completed(typing::slot(|_| {}), "fade {surface.")
    }),
    ("completion-block", || {
        completion("/go {surface.cue}\n/fade {ro")
    }),
    ("completion-triggers", || {
        completed(typing::triggers(true, |_| {}), "/fade {surface.")
    }),
    ("clip-triggers", clip_triggers),
    ("clip-path-variable", || shown(boxes::path_variable())),
    ("surface", surface),
    ("surface-number", || shown(boxes::surface_number())),
    ("particles", || shown(boxes::particles())),
    ("triggers", triggers),
    ("pads", || shown(pads()).sized(WIDE)),
    ("pads-map", pads_map),
    ("pads-hit", pads_hit),
    ("pads-off", pads_off),
    ("devices", devices),
    ("device-off", device_off),
    ("dial-focused", dial_focused),
    ("mixer", mixer),
    ("settings-midi", || {
        settings(crate::settings_pane::Tab::Midi)
    }),
    ("settings-display", || {
        settings(crate::settings_pane::Tab::Display)
    }),
    ("menu-slot", menu_slot),
    ("menu-header", menu_header),
    ("menu-sections", menu_sections),
    ("menu-route", menu_route),
    ("map-mode", || shown(boxes::mapping())),
    ("monitor-view", monitor_view),
    ("status-error", status_error),
    ("status-notice", || said(crate::status::Severity::Notice)),
    ("status-plain", || said(crate::status::Severity::Plain)),
    ("mixer-busy", mixer_busy),
    ("menu-colour", menu_colour),
    ("dropdown-open", dropdown_open),
    ("dropdown-hover", dropdown_hover),
    ("number-pressed", number_pressed),
    ("browser", browser),
    ("pads-refused", pads_refused),
    ("map-mode-keys", map_mode_keys),
    ("map-mode-scrolled", map_mode_scrolled),
    ("session-track-drag", session_track_drag),
    ("chain-empty", chain_empty),
    ("tooltip", tooltip),
];

fn shown(app: App) -> Window {
    Window::new(app)
}

fn act(app: &mut App, action: Grid) {
    boxes::send(app, Message::Grid(action));
}

fn edit(app: &mut App, edit: ProjectEdit) {
    app.engine.execute(Command::Edit(edit)).unwrap();
}

fn demo() -> App {
    boxes::load("../../examples/grid-demo.qtable")
}

fn clip_tracks(app: &App) -> Vec<TrackId> {
    app.project().clip_tracks().map(|track| track.id).collect()
}

fn first_clip(app: &App) -> (TrackId, usize) {
    let slot = |track: &qtable_engine::model::Track| {
        let at = track.slots.iter().position(|slot| slot.clip.is_some())?;
        Some((track.id, at))
    };
    app.project().tracks.iter().find_map(slot).unwrap()
}

/// A block of slots selected, and one clip switched off.
pub(super) fn session() -> Window {
    let mut app = demo();
    let (track, slot) = first_clip(&app);
    let next = clip_tracks(&app)[1];
    act(&mut app, Grid::Select(track, slot));
    let click = Grid::ClickClip {
        track: next,
        slot: slot + 1,
        range: true,
    };
    act(&mut app, click);
    let off = app.project().clip_tracks().skip(2).find_map(|track| {
        let slot = track.slots.iter().position(|slot| slot.clip.is_some())?;
        Some((track.id, slot))
    });
    let off = ProjectEdit::SetClipsActive {
        clips: vec![off.unwrap()],
        active: false,
    };
    edit(&mut app, off);
    shown(app)
}

/// Clips playing (one with a follow action queued), triggered and stopping, and a scene armed.
fn session_playing() -> Window {
    let mut window = session();
    let app = &mut window.app;
    let tracks = clip_tracks(app);
    let scenes: Vec<_> = app.project().scenes.iter().map(|s| s.id).collect();
    let snapshot = &mut app.snapshot;
    snapshot.playing = true;
    snapshot.last_triggered_scene = Some(scenes[1]);
    snapshot.queued_follow_scene = Some(scenes[2]);
    snapshot.scene_follow = Some(qtable_engine::engine::SceneFollowProgress {
        scene: scenes[1],
        launch_beat: BeatTime(0),
        due_beat: BeatTime(3840),
        progress: 0.4,
        remaining: BeatTime(2304),
    });
    snapshot.active_tracks = tracks[..1].to_vec();
    snapshot.pending_stops = vec![(tracks[2], BeatTime(960))];
    snapshot.pending_stop_slots = vec![(tracks[2], 1)];
    for (at, track) in snapshot.tracks.iter_mut().enumerate() {
        match at {
            0 | 2 | 3 => {
                track.playing_slot = Some(0);
                track.play_position_beats = Some(1.5);
                track.pass_progress = Some(0.375);
                track.queued_follow_slot = (at == 0).then_some(1);
            }
            1 => {
                track.triggered = Some(TriggeredSlot {
                    slot: 0,
                    launch_beat: BeatTime(960),
                });
            }
            _ => {}
        }
    }
    app.tick_count = 0;
    window
}

fn session_blink_off() -> Window {
    let mut window = session_playing();
    window.app.tick_count = 5;
    window
}

fn grouped() -> App {
    let project = crate::output_band::capture_project();
    let engine = qtable_engine::engine::Engine::new(project).unwrap();
    App::new(engine, "120.00".into(), None)
}

/// A group's own slot selected, and outputs beside it.
fn session_groups() -> Window {
    let mut app = grouped();
    let group = app.project().group_tracks().next().unwrap().id;
    let owner = crate::selection::ColumnOwner::Group(group);
    act(&mut app, Grid::SelectColumn(owner, Some(1)));
    shown(app)
}

fn session_group_folded() -> Window {
    let mut app = grouped();
    let group = app.project().group_tracks().next().unwrap().id;
    act(&mut app, Grid::ToggleGroup(group));
    act(&mut app, Grid::SelectGroup(group, false));
    shown(app)
}

/// Groups with clips at the least width, the last folded.
fn session_group_narrow() -> Window {
    let mut app = demo();
    let groups: Vec<_> = app.project().group_tracks().map(|track| track.id).collect();
    let least = ProjectEdit::SetTrackWidths {
        tracks: groups.clone(),
        width: Some(24),
    };
    edit(&mut app, least);
    act(&mut app, Grid::ToggleGroup(groups[groups.len() - 1]));
    shown(app)
}

fn session_scenes() -> Window {
    let mut app = demo();
    let scenes: Vec<_> = app.project().scenes.iter().map(|s| s.id).collect();
    act(&mut app, Grid::SelectScene(scenes[1]));
    app.selection.shift_down = true;
    act(&mut app, Grid::ClickScene(scenes[3]));
    app.selection.shift_down = false;
    shown(app)
}

fn move_to(window: &mut Window, position: Point) {
    window.cursor = position;
    window.event(Event::Mouse(mouse::Event::CursorMoved { position }));
}

/// A press at `from`, held and carried to `to`.
fn hold(window: &mut Window, from: Point, to: Point) {
    move_to(window, from);
    let press = mouse::Event::ButtonPressed(mouse::Button::Left);
    window.event(Event::Mouse(press));
    for step in 1..=4 {
        move_to(window, from + (to - from) * (step as f32 / 4.0));
    }
}

/// The first clip held over the empty slot below its neighbour.
fn session_clip_drag() -> Window {
    let mut window = shown(demo());
    hold(
        &mut window,
        Point::new(170.0, 77.0),
        Point::new(275.0, 98.0),
    );
    assert!(!window.app.engine.snapshot().playing);
    window
}

/// The second scene held on its way below the fourth.
fn session_scene_drag() -> Window {
    let mut window = shown(demo());
    hold(
        &mut window,
        Point::new(1340.0, 98.0),
        Point::new(1340.0, 150.0),
    );
    window.pointer_drawn = true;
    window
}

/// The fifth track's title held on its way past the sixth.
fn session_track_drag() -> Window {
    let mut window = shown(demo());
    hold(
        &mut window,
        Point::new(470.0, 56.0),
        Point::new(620.0, 56.0),
    );
    window.pointer_drawn = true;
    window
}

/// A track with no device, in the Device View.
fn chain_empty() -> Window {
    let mut app = demo();
    let track = clip_tracks(&app)[0];
    let devices: Vec<_> = (app.project().track(track).unwrap().devices.iter())
        .map(|device| device.id)
        .collect();
    edit(&mut app, ProjectEdit::RemoveDevices { devices });
    act(
        &mut app,
        Grid::SelectColumn(crate::selection::ColumnOwner::Track(track), None),
    );
    shown(app)
}

/// The pointer resting on a button of the status bar, whose name shows beside it.
fn tooltip() -> Window {
    let mut window = shown(demo());
    // Twice: the bubble opens on the first, and shows from the next one on.
    for x in [1076.0, 1077.0] {
        move_to(&mut window, Point::new(x, 888.0));
    }
    window.pointer_drawn = true;
    window
}

/// The pointer on a clip's launch button.
fn session_hover() -> Window {
    let mut window = shown(demo());
    move_to(&mut window, Point::new(124.0, 119.0));
    window.pointer_drawn = true;
    window
}

/// The pointer on a segment of the envelope shown.
fn clip_segment_hover() -> Window {
    let mut window = clip_tab(lane_view::EditorTab::Envelopes);
    move_to(&mut window, Point::new(480.0, 613.0));
    window.pointer_drawn = true;
    window
}

fn session_rename() -> Window {
    let mut app = demo();
    let (track, slot) = first_clip(&app);
    act(&mut app, Grid::Select(track, slot));
    let rename = crate::clip_shortcuts::Shortcut::Rename;
    boxes::send(&mut app, Message::ClipShortcut(rename));
    shown(app)
}

fn main_column() -> Window {
    let mut app = demo();
    let main = app.project().main.id;
    let owner = crate::selection::ColumnOwner::Track(main);
    act(&mut app, Grid::SelectColumn(owner, None));
    shown(app)
}

const LANES: &str = "tests/fixtures/lanes.ron";

/// The first clip of `fixture`, open in a tall Detail View.
fn clip_of(fixture: &str) -> App {
    let mut app = boxes::load(fixture);
    let (track, slot) = first_clip(&app);
    act(&mut app, Grid::OpenClip(track, slot));
    event_editor::reconcile(&mut app);
    app.dividers.capture_lanes();
    app
}

fn clip_tab(tab: lane_view::EditorTab) -> Window {
    let mut app = clip_of(LANES);
    let (track, slot) = first_clip(&app);
    let choose = Inspector::ChooseTab(track, slot, tab);
    boxes::send(&mut app, Message::Inspector(choose));
    shown(app)
}

/// The overview with a playhead, the first envelope overridden by hand and the rest followed.
fn clip_playing() -> Window {
    let mut window = clip_tab(lane_view::EditorTab::Overview);
    let app = &mut window.app;
    let (track, slot) = first_clip(app);
    let clip = app.project().clip(track, slot).unwrap().clone();
    let targets = clip.lanes.iter().filter_map(|lane| lane.envelope());
    let automation = targets.enumerate().map(|(at, envelope)| AutomationValue {
        field: qtable_engine::model::FieldRef {
            parameter: qtable_engine::model::ParameterRef {
                track,
                device: envelope.target.device,
                key: envelope.target.parameter.clone(),
            },
            field: envelope.target.field.clone(),
        },
        value: 0.5,
        state: if at == 0 {
            AutomationState::Overridden
        } else {
            AutomationState::Following
        },
    });
    app.snapshot.automation = automation.collect();
    app.snapshot.playing = true;
    app.snapshot.clip_positions = vec![ClipPosition {
        track,
        clip: clip.id,
        position: BeatTime(1440),
    }];
    let playing = app.snapshot.tracks.iter_mut().find(|t| t.id == track);
    let playing = playing.unwrap();
    playing.playing_slot = Some(slot);
    playing.play_position_beats = Some(1.5);
    playing.pass_progress = Some(0.375);
    window
}

/// A range of time selected on several lanes.
fn clip_region() -> Window {
    let mut app = clip_of(LANES);
    event_editor::content::capture(&mut app);
    shown(app)
}

/// Three lanes selected by their headers, under the lane menu.
fn clip_lane_menu() -> Window {
    let mut app = clip_of(LANES);
    event_editor::lanes::capture(&mut app, "menu");
    shown(app)
}

fn clip_view(scenario: &str) -> Window {
    let mut app = clip_of(LANES);
    lane_view::capture(&mut app, scenario);
    let task = lane_view::capture_chooser(&mut app, scenario);
    let mut window = shown(app);
    window.task(task);
    window
}

fn clip_draw() -> Window {
    let mut app = clip_of(LANES);
    event_editor::drawing::capture(&mut app, "steps");
    shown(app)
}

fn clip_messages() -> Window {
    shown(clip_of("tests/fixtures/messages.ron"))
}

/// The list of what may be typed, as `text` leaves it in the Message field.
fn completion(text: &str) -> Window {
    completed(typing::message_field(|_| {}), text)
}

/// The list as `text` leaves it, typed in one of the places it opens, line by line.
fn completed(mut typing: typing::Typing, text: &str) -> Window {
    for (at, line) in text.lines().enumerate() {
        if at > 0 {
            let enter = iced::keyboard::Key::Named(iced::keyboard::key::Named::Enter);
            typing.window.chord(enter, iced::keyboard::Modifiers::SHIFT);
        }
        typing.text(line);
    }
    typing.window
}

fn clip_triggers() -> Window {
    let mut app = clip_of("tests/fixtures/triggers-lanes.ron");
    event_editor::capture_open_groups(&mut app);
    shown(app)
}

/// The device chain of the first track of `set`.
fn chain_of(set: &str) -> App {
    let mut app = boxes::load(set);
    let track = clip_tracks(&app)[0];
    act(&mut app, Grid::SelectTrack(track, false));
    let devices = crate::detail_switch::View::Devices;
    boxes::send(&mut app, Message::ShowDetailView(devices));
    app
}

const SURFACES: &str = "../../examples/surfaces.qtable";

fn surface() -> Window {
    shown(chain_of(SURFACES))
}

fn triggers() -> Window {
    shown(chain_of("../../examples/triggers.qtable"))
}

/// Wide enough for the whole of a long chain.
const WIDE: Size = Size::new(1900.0, 900.0);

/// Every size of pad an event has, with a short name, a long one, and the mark of a variable; then the
/// tall rows of a short list of triggers.
fn pads() -> App {
    use qtable_engine::edit::{
        DefinitionEdit, FieldVariable, NewTriggerRow, SurfaceEdit, TriggersEdit,
    };
    use qtable_engine::model::{FieldType, OscAddress, VariableValues};
    let mut app = demo();
    let track = clip_tracks(&app)[0];
    let long = "House lights to half and out";
    // Each event's name, how many arguments have a control, and whether one takes the variable.
    let faces: [&[(&str, usize, bool)]; 2] = [
        &[
            ("Go", 0, false),
            ("Select", 0, true),
            (long, 0, false),
            ("House lights to half", 0, true),
            ("Blackout", 0, false),
        ],
        &[
            ("Flash", 2, false),
            ("Spot", 1, false),
            (long, 1, false),
            ("Dim", 1, true),
            ("House lights to", 1, true),
            ("Fade", 1, false),
        ],
    ];
    // Folded, as they are played.
    let add = |app: &mut App, kind| {
        let at = None;
        edit(app, ProjectEdit::AddDevice { track, kind, at });
        let device = app.project().track(track).unwrap().devices.last();
        let device = device.unwrap().id;
        let expanded = false;
        edit(app, ProjectEdit::SetDeviceExpanded { device, expanded });
        device
    };
    for events in faces {
        let device = add(&mut app, NewDevice::Surface);
        let variable = SurfaceEdit::AddVariable {
            name: "track".into(),
            values: VariableValues::parse("1..4").unwrap(),
        };
        edit(
            &mut app,
            ProjectEdit::EditSurface {
                device,
                edit: variable,
            },
        );
        for (index, &(name, controls, linked)) in events.iter().enumerate() {
            let define = |app: &mut App, change| {
                let change = ProjectEdit::edit_definition_of(app.project(), device, change);
                edit(app, change.unwrap());
            };
            let event = |app: &App| {
                let surface = app.project().device(device).unwrap().1;
                surface
                    .surface_view(&app.project().definitions)
                    .unwrap()
                    .events()[index]
                    .clone()
            };
            let path = OscAddress::Relative(format!("/cue/{index}"));
            define(
                &mut app,
                DefinitionEdit::AddEvent {
                    path,
                    name: name.into(),
                },
            );
            let entry = event(&app).key;
            for _ in 0..controls + usize::from(linked) {
                let value_type = FieldType::Float;
                define(
                    &mut app,
                    DefinitionEdit::AddField {
                        entry: entry.clone(),
                        value_type,
                    },
                );
            }
            if linked {
                let field = event(&app).fields[0].key.clone();
                let variable = FieldVariable::Named("track".into());
                define(
                    &mut app,
                    DefinitionEdit::SetFieldVariable {
                        entry,
                        field,
                        variable,
                    },
                );
            }
        }
    }
    let device = add(&mut app, NewDevice::Triggers);
    let row = |name: &str, text: &str| NewTriggerRow {
        name: name.into(),
        text: text.into(),
    };
    let rows = vec![
        row("House to half", "/house 0.5"),
        row("", "/cue/go 14"),
        row(long, "/house 0"),
    ];
    let change = TriggersEdit::Add { before: None, rows };
    edit(
        &mut app,
        ProjectEdit::EditTriggers {
            device,
            edit: change,
        },
    );
    act(&mut app, Grid::SelectTrack(track, false));
    let devices = crate::detail_switch::View::Devices;
    boxes::send(&mut app, Message::ShowDetailView(devices));
    app
}

fn pads_map() -> Window {
    let mut app = pads();
    app.map_mode.on = true;
    shown(app).sized(WIDE)
}

/// Every pad just after a hit.
fn pads_hit() -> Window {
    use qtable_engine::model::EventRef;
    let mut app = pads();
    let track = clip_tracks(&app)[0];
    // A flash that outlasts the drawing.
    let later = std::time::Instant::now() + std::time::Duration::from_secs(600);
    let mut keys = vec![];
    for device in &app.project().track(track).unwrap().devices {
        if let Some(surface) = device.surface_view(&app.project().definitions) {
            keys.extend(
                surface
                    .events()
                    .iter()
                    .map(|event| (device.id, event.key.clone())),
            );
        }
        if let qtable_engine::model::DeviceKind::Triggers(list) = &device.kind {
            keys.extend(list.entries.iter().map(|row| (device.id, row.key.clone())));
        }
    }
    for (device, key) in keys {
        app.event_feedback
            .fired(track, EventRef { device, key }, later);
    }
    shown(app).sized(WIDE)
}

fn pads_off() -> Window {
    let mut app = pads();
    let track = clip_tracks(&app)[0];
    let devices = &app.project().track(track).unwrap().devices;
    let devices = devices.iter().map(|device| device.id).collect();
    let active = false;
    edit(&mut app, ProjectEdit::SetDevicesActive { devices, active });
    shown(app).sized(WIDE)
}

/// A selected Particles and a Monitor before the set's own devices.
fn devices() -> Window {
    let mut app = chain_of(SURFACES);
    let track = clip_tracks(&app)[0];
    for kind in [NewDevice::Monitor, NewDevice::Particles] {
        let first = app.project().track(track).unwrap().devices[0].id;
        let at = Some(qtable_engine::model::ChainGap::Before(first));
        edit(&mut app, ProjectEdit::AddDevice { track, kind, at });
    }
    let first = app.project().track(track).unwrap().devices[0].id;
    let select = crate::device_chain::Action::Select(first);
    boxes::send(&mut app, Message::Device(select));
    shown(app).sized(WIDE)
}

fn device_off() -> Window {
    let mut app = chain_of(SURFACES);
    crate::detail_switch::capture(&mut app, "device-off");
    shown(app)
}

/// A dial with the focus brackets.
fn dial_focused() -> Window {
    let face = typing_tests::surface(qtable_engine::model::Control::Dial, true);
    let (mut window, control) = (face.window, face.control);
    boxes::send(&mut window.app, Message::ControlFocused(control));
    window
}

/// Every kind of strip's band, one track switched off.
fn mixer() -> Window {
    let mut app = grouped();
    let tracks = clip_tracks(&app);
    let off = ProjectEdit::SetActive {
        strips: vec![tracks[0]],
        active: false,
    };
    edit(&mut app, off);
    let owner = crate::selection::ColumnOwner::Track(tracks[1]);
    act(&mut app, Grid::SelectColumn(owner, None));
    use crate::inspector_panel::Tab;
    for tab in [Tab::Track, Tab::Output, Tab::Main] {
        app.detail_layout.toggle(tab, crate::detail_layout::OUTPUT);
    }
    shown(app)
}

fn settings(tab: crate::settings_pane::Tab) -> Window {
    let mut app = demo();
    app.remote.hold_midi_ports();
    app.open_overlay(Overlay::Settings(tab));
    shown(app)
}

fn menu(mut app: App, target: MenuTarget) -> Window {
    let at = Point::new(260.0, 120.0);
    app.open_overlay(Overlay::Context(OpenMenu { at, target }));
    shown(app)
}

/// The clip menu, which holds the colour swatches.
fn menu_slot() -> Window {
    let mut app = demo();
    let (track, slot) = first_clip(&app);
    act(&mut app, Grid::Select(track, slot));
    menu(app, MenuTarget::Slot)
}

fn menu_header() -> Window {
    let app = demo();
    let track = clip_tracks(&app)[0];
    menu(app, MenuTarget::Header(track))
}

fn menu_sections() -> Window {
    let mut app = demo();
    app.open_overlay(Overlay::SectionsMenu);
    shown(app)
}

fn menu_route() -> Window {
    let mut app = grouped();
    let track = clip_tracks(&app)[0];
    app.open_overlay(Overlay::Dropdown(crate::overlay::OpenDropdown {
        at: crate::control::menu::Anchor::point(Point::new(300.0, 200.0)),
        owner: crate::overlay::DropdownOwner::Route(track),
        highlight: Some(1),
        anchor_pending: false,
    }));
    shown(app)
}

fn monitor_view() -> Window {
    let mut app = demo();
    crate::sidebar::monitor::capture(&mut app, false);
    shown(app)
}

/// The status bar saying what went wrong, and the field that caused it.
fn status_error() -> Window {
    let mut app = demo();
    boxes::send(&mut app, Message::TempoChanged("fast".into()));
    boxes::send(&mut app, Message::TempoSubmitted);
    shown(app)
}

/// The status bar with a message that is no error.
fn said(severity: crate::status::Severity) -> Window {
    let mut app = demo();
    app.status.show("Outputs off: Lights", severity);
    shown(app)
}

/// Strips that send, one soloed, and an Output that is deferring, whose host doesn't resolve.
fn mixer_busy() -> Window {
    use crate::meter_flow::{Flow, Pattern};
    use qtable_engine::scheduler::Throughput;
    let mut app = demo();
    let tracks = clip_tracks(&app);
    let solo = crate::mixer_band::MixerMessage::Solo(tracks[1]);
    boxes::send(&mut app, Message::Mixer(solo));
    let outputs: Vec<_> = app.project().outputs.iter().map(|o| o.id).collect();
    for strip in tracks.iter().chain(&outputs) {
        let flow = Flow::simulated(Pattern::Stream(40.0));
        app.meter_flows.hold(*strip, flow);
    }
    let sending = |deferring| Throughput {
        messages: 90,
        deferring,
        ..Throughput::default()
    };
    app.snapshot.output_throughput =
        vec![(outputs[0], sending(true)), (outputs[1], sending(false))];
    app.snapshot.unresolved_outputs = vec![qtable_engine::resolver::UnresolvedOutput {
        id: outputs[0],
        reason: "no such host".into(),
    }];
    let owner = crate::selection::ColumnOwner::Track(outputs[0]);
    act(&mut app, Grid::SelectColumn(owner, None));
    shown(app)
}

/// A track's menu, with the ring on its own colour.
fn menu_colour() -> Window {
    let mut app = demo();
    let track = clip_tracks(&app)[0];
    let colour = qtable_engine::model::LIVE_CLIP_PALETTE[16];
    edit(&mut app, ProjectEdit::RecolourTrack { track, colour });
    menu(app, MenuTarget::Header(track))
}

/// The launch quantisation's dropdown, in the control bar.
const DROPDOWN: Point = Point::new(466.0, 15.0);

fn dropdown_open() -> Window {
    let mut window = shown(demo());
    hold(&mut window, DROPDOWN, DROPDOWN);
    let release = mouse::Event::ButtonReleased(mouse::Button::Left);
    window.event(Event::Mouse(release));
    window.pointer_drawn = true;
    window
}

fn dropdown_hover() -> Window {
    let mut window = shown(demo());
    move_to(&mut window, DROPDOWN);
    window.pointer_drawn = true;
    window
}

/// The tempo, held.
fn number_pressed() -> Window {
    let mut window = shown(demo());
    let tempo = Point::new(340.0, 15.0);
    hold(&mut window, tempo, tempo);
    window.pointer_drawn = true;
    window
}

fn browser() -> Window {
    let mut app = demo();
    crate::sidebar::show(&mut app, crate::sidebar::ColumnView::Browser);
    app.focus = crate::focus::Focus::Browser;
    shown(app)
}

/// Rows of a Triggers list whose last hit sent nothing.
fn pads_refused() -> Window {
    use qtable_engine::model::{DeviceKind, EventRef, MessageBlock};
    let mut app = pads();
    let track = clip_tracks(&app)[0];
    let mut refused = vec![];
    for device in &app.project().track(track).unwrap().devices {
        if let DeviceKind::Triggers(list) = &device.kind {
            refused.extend(list.entries.iter().take(2).map(|row| EventRef {
                device: device.id,
                key: row.key.clone(),
            }));
        }
    }
    for event in refused {
        (app.event_feedback).sent_nothing(event, MessageBlock::parse("/go").unwrap());
    }
    shown(app).sized(WIDE)
}

/// Map Mode over scenes and tracks that don't fit, scrolled so that a scene is cut at each end.
fn map_mode_scrolled() -> Window {
    let mut window = shown(crate::grid::map_tints_tests::app());
    // Sideways over the tracks, then down over Main: iced keeps a second turn of the wheel for what the
    // first one moved.
    for (at, x, y) in [(600.0, -50.0, 0.0), (1350.0, 0.0, -70.0)] {
        window.cursor = Point::new(at, 100.0);
        let delta = mouse::ScrollDelta::Pixels { x, y };
        window.event(Event::Mouse(mouse::Event::WheelScrolled { delta }));
    }
    window
}

/// Key Map Mode, with two controls that a key drives.
fn map_mode_keys() -> Window {
    use crate::map_mode::{Action, keys::tests::bind};
    use qtable_engine::model::ControlRef;
    let mut app = demo();
    let (track, slot) = first_clip(&app);
    bind(&mut app, "a", ControlRef::TrackActivator(track));
    let scene = app.project().scenes[slot].id;
    bind(&mut app, "g", ControlRef::ClipSlot { track, scene });
    boxes::send(&mut app, Message::Map(Action::ToggleKey));
    shown(app)
}
