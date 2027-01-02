//! What the pictures show: each main view of the window, in the states that draw a colour of their own.
use super::*;
use crate::completion::tests as typing;
use crate::context_menu::{MenuTarget, OpenMenu};
use crate::control::xy_path::tests as xy_path;
use crate::control_focus::View;
use crate::drafts::{ControlId, DraftKey, LfoField};
use crate::grid::Action as Grid;
use crate::inspector::{Message as Inspector, event_editor, lane_view};
use crate::overlay::Overlay;
use qtable_engine::model::{ArgumentRef, FieldType, Figure, Project};
use qtable_engine::scheduler::{AutomationState, AutomationValue, ClipPosition};

pub(super) type Scene = (&'static str, fn() -> Window);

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
    ("clip-unlinked-narrow", || {
        clip_view("opacity-unlinked").sized(LEAST)
    }),
    ("clip-no-lane", || clip_view("no-lane")),
    ("clip-chooser", || clip_view("device-chooser")),
    ("clip-draw", clip_draw),
    ("clip-place", || clip_place(Some(2))),
    ("clip-place-playing", || clip_place(None)),
    ("clip-place-low", || clip_place(Some(2)).sized(LOW)),
    ("clip-place-narrow", || clip_place(Some(2)).sized(SLIM)),
    ("clip-place-overview", clip_place_overview),
    ("clip-place-chosen", clip_place_chosen),
    ("clip-place-overridden", clip_place_overridden),
    ("clip-place-crossing", || clip_path(xy_path::crossing())),
    ("clip-place-back", || clip_path(xy_path::back_and_forth())),
    ("clip-place-round", || clip_path(xy_path::circle())),
    ("clip-place-two", || clip_path(xy_path::two_points())),
    ("clip-place-circle", || clip_place_figure(Figure::Circle)),
    ("clip-place-line", || clip_place_figure(Figure::Line)),
    ("clip-place-eight", || clip_place_figure(Figure::Eight)),
    ("clip-place-stroke", clip_place_stroke),
    ("clip-place-stroke-cut", clip_place_stroke_cut),
    ("clip-place-closing", clip_place_closing),
    ("clip-place-menu", clip_place_menu),
    ("clip-place-zoomed", || {
        clip_zoomed(on_place(placed(), Some(2)))
    }),
    ("clip-events-zoomed", || {
        clip_zoomed(clip_of("tests/fixtures/messages.ron"))
    }),
    ("face-pads", face_pads),
    ("clip-colour", || clip_colour(Some(4))),
    ("clip-colour-playing", || clip_colour(None)),
    ("clip-colour-low", || clip_colour(Some(4)).sized(LOW)),
    ("clip-colour-narrow", || clip_colour(Some(4)).sized(SLIM)),
    ("clip-colour-overview", clip_colour_overview),
    ("clip-colour-overridden", clip_colour_overridden),
    ("clip-colour-fades", clip_colour_fades),
    ("clip-colour-popup", clip_colour_popup),
    ("clip-colour-empty", clip_colour_empty),
    ("face-colour-playing", face_colour_playing),
    ("clip-colour-one", || {
        clip_one_colour(FieldType::Colour).sized(TALLER)
    }),
    ("face-colour-one", || face_one_colour(FieldType::Colour)),
    ("face-colour-hex", || face_one_colour(FieldType::String)),
    ("face-colour-event", face_event_colour),
    ("clip-hit-colour", clip_hit_colour),
    ("clip-hit-colour-popup", clip_hit_colour_popup),
    ("clip-span", || clip_span(Some(1))),
    ("clip-span-playing", || clip_span(None)),
    ("clip-span-low", || clip_span(Some(1)).sized(LOW)),
    ("clip-span-narrow", || clip_span(Some(1)).sized(SLIM)),
    ("clip-span-overview", clip_span_overview),
    ("clip-span-overridden", clip_span_overridden),
    ("clip-span-empty", clip_span_empty),
    ("clip-span-unlinked", clip_span_unlinked),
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
    ("surface-argument", surface_argument),
    ("surface-field", surface_field),
    ("surface-closed", || {
        shown(surface_of_two_arguments().0).sized(WIDE)
    }),
    ("surface-variable-added", surface_variable_added),
    ("surface-control-menu", surface_control_menu),
    ("surface-add-menu", surface_add_menu),
    ("surface-resolume-composition", || resolume("Composition")),
    ("surface-resolume-layer", || resolume("Layer")),
    ("surface-resolume-clip", || resolume("Clip")),
    ("surface-values-added", surface_values_added),
    ("surface-number", || shown(boxes::surface_number())),
    ("particles", || shown(boxes::particles())),
    ("particles-argument", particles_argument),
    ("triggers", triggers),
    ("triggers-closed", || {
        let mut app = chain_of("../../examples/triggers.qtable");
        let device = app.project().tracks[0].devices[0].id;
        let expanded = false;
        edit(
            &mut app,
            ProjectEdit::SetDeviceExpanded { device, expanded },
        );
        shown(app)
    }),
    ("pads", || shown(pads()).sized(WIDE)),
    ("pads-map", pads_map),
    ("pads-hit", pads_hit),
    ("pads-off", pads_off),
    ("pads-on-stop", || on_stop(false).0),
    ("pads-on-stop-open", || on_stop(true).0),
    ("pads-on-stop-menu", on_stop_menu),
    ("delivery", || delivery(true)),
    ("delivery-closed", || delivery(false)),
    ("delivery-off", delivery_off),
    ("delivery-map", delivery_map),
    ("remap", || remap(true)),
    ("remap-closed", || remap(false)),
    ("remap-many", remap_many),
    ("remap-open", || remap_freq(true, None)),
    ("remap-open-closed", || remap_freq(false, None)),
    ("remap-just-set", || remap_freq(true, Some(2000.0))),
    ("remap-new", || remap_new(true)),
    ("remap-new-closed", || remap_new(false)),
    ("remap-split", || remap_split(true)),
    ("remap-split-closed", || remap_split(false)),
    ("remap-variable", || remap_send_as(true, "0..48")),
    ("remap-variable-closed", || {
        remap_send_as(false, "strings, brass, choir")
    }),
    ("lfo", || lfo(2)),
    ("lfo-many", || lfo(8)),
    ("lfo-new", || lfo(0)),
    ("lfo-in-the-tab", lfo_in_the_tab),
    ("lfo-row-menu", lfo_row_menu),
    ("lfo-off", lfo_off),
    ("lfo-depth", lfo_depth),
    ("lfo-menu", || lfo_menu(1)),
    ("lfo-menu-many", || lfo_menu(60)),
    ("lfo-menu-pad", lfo_menu_pad),
    ("moved", || moved::every_kind(moved::State::Playing)),
    ("moved-off", || moved::every_kind(moved::State::Off)),
    ("moved-held", || moved::every_kind(moved::State::Held)),
    ("moved-hand-slider", || {
        moved::under_a_hand("Speed", 24.0, 0.0)
    }),
    ("moved-hand-steps", || {
        moved::under_a_hand("Voices", 40.0, 0.0)
    }),
    ("moved-hand-dial", || {
        moved::under_a_hand("Gain", 0.0, -20.0)
    }),
    ("moved-hand-number", || {
        moved::under_a_hand("Rate", 0.0, -20.0)
    }),
    ("moved-hand-pad", || {
        moved::under_a_hand("Beam X", 24.0, -12.0)
    }),
    ("moved-hand-span", || {
        moved::under_a_hand("Window Low", 10.0, 0.0)
    }),
    ("moved-together", moved::together),
    ("moved-particles", || {
        moved::device_of(boxes::particles(), 0)
    }),
    ("moved-delivery", || {
        moved::device_of(delivery_app(true).0, 2)
    }),
    ("moved-remap", || {
        moved::device_of(remap_freq(true, None).app, 1)
    }),
    ("moved-told", moved::told_of),
    ("moved-menu", moved::menu),
    ("mod-tab-lfo", mod_tab::of_an_lfo),
    ("mod-tab-open", mod_tab::of_an_opened_device),
    ("mod-tab-control", mod_tab::of_a_control),
    ("mod-tab-pad", mod_tab::of_a_pad),
    ("mod-tab-all", mod_tab::of_the_set),
    ("mod-tab-none", mod_tab::of_a_set_with_none),
    ("mod-tab-long", mod_tab::of_long_names),
    ("mod-tab-filter", mod_tab::of_a_filter),
    ("mod-tab-menu", mod_tab::of_a_control_menu),
    ("mod-tab-twins", mod_tab::of_twins),
    ("mod-tab-add", mod_tab::of_a_row_to_add),
    ("mod-tab-adds", || mod_tab::under_the_pointer("Haze")),
    ("mod-tab-adds-pad", || mod_tab::under_the_pointer("Beam")),
    ("mod-tab-cannot", || mod_tab::under_the_pointer("Strobe")),
    ("mod-tab-new", mod_tab::of_a_new_lfo),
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
    ("settings-launch", || {
        settings(crate::settings_pane::Tab::Launch)
    }),
    ("menu-slot", menu_slot),
    ("menu-header", menu_header),
    ("menu-sections", menu_sections),
    ("menu-route", menu_route),
    ("map-mode", || shown(boxes::mapping())),
    ("menu-ground", menu_ground),
    ("monitor-view", monitor_view),
    ("monitor-changed", monitor_changed),
    ("status-error", status_error),
    ("status-notice", || said(crate::status::Severity::Notice)),
    ("status-plain", || said(crate::status::Severity::Plain)),
    ("mixer-busy", mixer_busy),
    ("mixer-score", || mixer_score("set")),
    ("mixer-score-full", || mixer_score("all")),
    ("mixer-bands-colours", mixer_bands),
    ("menu-colour", menu_colour),
    ("dropdown-open", dropdown_open),
    ("dropdown-hover", dropdown_hover),
    ("number-pressed", number_pressed),
    ("browser", browser),
    ("browser-app", || browser_app(false)),
    ("browser-app-menu", || browser_app(true)),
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

pub(super) fn first_clip(app: &App) -> (TrackId, usize) {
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

pub(super) const LANES: &str = "tests/fixtures/lanes.ron";

/// The first clip of `fixture`, open in a tall Detail View.
pub(super) fn clip_of(fixture: &str) -> App {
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
        clip: None,
    });
    let automation = automation.collect();
    play(app, BeatTime(1440), automation);
    window
}

/// The first clip playing, at `position` of its four beats.
fn play(app: &mut App, position: BeatTime, automation: Vec<AutomationValue>) {
    let (track, slot) = first_clip(app);
    let clip = app.project().clip(track, slot).unwrap().id;
    let beats = position.ticks() as f64 / 960.0;
    app.snapshot.automation = automation;
    app.snapshot.playing = true;
    app.snapshot.clip_positions = vec![ClipPosition {
        track,
        clip,
        position,
    }];
    let playing = app.snapshot.tracks.iter_mut().find(|t| t.id == track);
    let playing = playing.unwrap();
    playing.playing_slot = Some(slot);
    playing.play_position_beats = Some(beats);
    playing.pass_progress = Some(beats / 4.0);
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

/// A clip with a lane of places: a circle, a jump, a hold and a line.
fn placed() -> App {
    placed_with(crate::inspector::lane_kind::tests::circle_and_line())
}

fn placed_with(points: Vec<qtable_engine::model::Breakpoint>) -> App {
    use crate::inspector::lane_kind::tests::placed;
    with_lane(|project| placed(project, points))
}

/// The first clip of a set of lanes, once `lane` has added one.
fn with_lane(lane: impl FnOnce(Project) -> Project) -> App {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let project = qtable_engine::file::load(root.join(LANES)).unwrap();
    let engine = Engine::new(lane(project)).unwrap();
    let mut app = App::new(engine, "120.00".into(), None);
    let (track, slot) = first_clip(&app);
    act(&mut app, Grid::OpenClip(track, slot));
    event_editor::reconcile(&mut app);
    app.dividers.capture_lanes();
    app
}

/// Its Envelopes tab, with a point chosen or with the playhead part way round the circle.
fn clip_place(point: Option<usize>) -> Window {
    let mut window = shown(on_place(placed(), point));
    if point.is_none() {
        let (track, _) = first_clip(&window.app);
        at_place(&mut window.app, track);
    }
    window
}

/// Four of its points chosen, in their box.
fn clip_place_chosen() -> Window {
    shown(on_place(placed(), 3..7))
}

/// Playing, once a hand has taken the pad.
fn clip_place_overridden() -> Window {
    let mut window = clip_place(None);
    for value in &mut window.app.snapshot.automation {
        value.clip = Some(value.value);
        value.value = 25.0;
        value.state = AutomationState::Overridden;
    }
    event_editor::reconcile(&mut window.app);
    window
}

fn clip_path(points: Vec<qtable_engine::model::Breakpoint>) -> Window {
    shown(on_place(placed_with(points), None))
}

/// The place's lane with its middle two beats selected.
fn place_selected() -> App {
    let mut app = on_place(placed_with(xy_path::two_points()), None);
    let (track, slot) = first_clip(&app);
    let key = event_editor::ClipKey {
        track,
        slot,
        id: app.project().clip(track, slot).unwrap().id,
        epoch: app.clip_view.editor.epoch,
    };
    let lane = crate::inspector::lane_kind::tests::place("x");
    let lane = event_editor::lanes::Identity::Envelope(lane);
    let range = BeatTime(960)..BeatTime(2880);
    let selection = event_editor::content::Selection::time(key, range, vec![lane]);
    event_editor::handle(&mut app, event_editor::Action::Content(selection));
    app
}

fn clip_place_figure(figure: Figure) -> Window {
    let mut app = place_selected();
    let key = app.clip_view.editor.content.as_ref().unwrap().key;
    let place = event_editor::shapes::Place::Selection;
    let insert = event_editor::Action::InsertFigure(key, app.project_revision(), figure, place);
    event_editor::handle(&mut app, insert);
    shown(app)
}

/// Draw Mode, in the middle of a stroke over the selection.
fn clip_place_stroke() -> Window {
    stroking(place_selected())
}

/// The same with no selection, from half a beat before the clip's end: the rest is past it.
fn clip_place_stroke_cut() -> Window {
    let mut app = place_selected();
    let mut selection = app.clip_view.editor.content.clone().unwrap();
    selection.range = BeatTime(3360)..BeatTime(3360);
    event_editor::handle(&mut app, event_editor::Action::Content(selection));
    stroking(app)
}

fn stroking(mut app: App) -> Window {
    app.clip_view.editor.draw.on = true;
    let mut window = shown(app);
    let place = |step: u16| {
        let part = f32::from(step) / 60.0;
        let turn = part * 1.6 * std::f32::consts::TAU;
        let out = 30.0 + 80.0 * part;
        Point::new(400.0 + out * turn.cos(), 628.0 - out * turn.sin())
    };
    hold(&mut window, place(0), place(1));
    // A second for the whole of it.
    let clock = crate::gesture_clock::test::Clock::new();
    for step in 2..=60 {
        clock.advance(std::time::Duration::from_millis(17));
        move_to(&mut window, place(step));
    }
    window.pointer_drawn = true;
    window
}

/// In the middle of a drag that brings a smooth path's end to its start, where it takes hold.
fn clip_place_closing() -> Window {
    use crate::inspector::lane_kind::tests::at;
    let open = [
        [20.0, 30.0],
        [30.0, 70.0],
        [60.0, 85.0],
        [85.0, 45.0],
        [60.0, 15.0],
    ];
    let open = (0u64..).zip(open).map(|(i, p)| at(i * 960, p).smooth());
    let mut window = clip_path(open.collect());
    // The pad's room, 269 points each way round this.
    let there = |[x, y]: [f32; 2]| Point::new(401.4 + (x - 50.0) * 2.69, 627.5 - (y - 50.0) * 2.69);
    hold(&mut window, there([60.0, 15.0]), there([21.5, 28.5]));
    window.pointer_drawn = true;
    window
}

fn clip_place_menu() -> Window {
    let mut window = shown(place_selected());
    move_to(&mut window, Point::new(900.0, 610.0));
    let right = mouse::Event::ButtonPressed(mouse::Button::Right);
    window.event(Event::Mouse(right));
    window
}

/// The place's lane in the Envelopes tab, with these of its points chosen.
fn on_place(app: App, points: impl IntoIterator<Item = usize>) -> App {
    on_lane(app, crate::inspector::lane_kind::tests::place("x"), points)
}

/// The lane of `target` in the Envelopes tab, with these of its points chosen.
fn on_lane(mut app: App, target: ArgumentRef, points: impl IntoIterator<Item = usize>) -> App {
    let (track, slot) = first_clip(&app);
    lane_view::choose_control(&mut app, track, slot, target.clone());
    for index in points {
        let clip = app.project().clip(track, slot).unwrap().id;
        let lane = event_editor::PointTarget {
            key: event_editor::ClipKey {
                track,
                slot,
                id: clip,
                epoch: app.clip_view.editor.epoch,
            },
            revision: app.project_revision(),
            target: target.clone(),
        };
        event_editor::handle(&mut app, event_editor::Action::PickPoint(lane, index));
        app.clip_view.editor.shift_down = true;
    }
    app.clip_view.editor.shift_down = false;
    app
}

fn at_place(app: &mut App, track: TrackId) {
    use crate::inspector::lane_kind::tests::place;
    follow(app, track, [(place("x"), 71.0), (place("y"), 71.0)]);
}

/// Playing, with a clip's lanes giving these arguments these values.
fn follow<const N: usize>(app: &mut App, track: TrackId, held: [(ArgumentRef, f64); N]) {
    let automation = held.map(|(argument, value)| AutomationValue {
        field: argument.on(track),
        value,
        state: AutomationState::Following,
        clip: None,
    });
    play(app, BeatTime(1200), automation.into());
    event_editor::reconcile(app);
}

/// The clip shown at its middle half, so that what it draws is cut to the time area.
fn clip_zoomed(mut app: App) -> Window {
    let (track, slot) = first_clip(&app);
    let clip = app.project().clip(track, slot).unwrap();
    let (id, length) = (clip.id, clip.region().end.ticks() as f64);
    let key = event_editor::ClipKey {
        track,
        slot,
        id,
        epoch: app.clip_view.editor.epoch,
    };
    let half = crate::control::time_axis::Window {
        start: length / 4.0,
        visible: length / 2.0,
    };
    event_editor::handle(&mut app, event_editor::Action::Zoom(key, Some(half)));
    assert!(
        app.clip_view
            .editor
            .zooms
            .window(track, id, BeatTime(length as u64))
            .is_some()
    );
    shown(app)
}

/// Pads that no clip moves, on a Surface's face: one at its default that springs back, and one a hand has
/// moved.
fn face_pads() -> Window {
    use qtable_engine::model::{DeviceId, JointRelease};
    let mut window = many_pads(2, |at, pad| {
        if at == 0 {
            pad.fields[0].joint.as_mut().unwrap().release = JointRelease::Spring;
        }
    });
    let definition = window.app.project().definition_of(DeviceId(1)).unwrap();
    let last = definition.parameters.last().unwrap();
    let field = crate::device_chain::surface_face::FaceField {
        device: DeviceId(1),
        entry: last.key.clone(),
        field: last.fields[0].key.clone(),
        parameter: true,
    };
    use crate::device_chain::{Action, surface_face as face};
    let to = face::Action::Place(field, [Some(0.8), Some(0.7)], true);
    boxes::send(&mut window.app, Message::Device(Action::Surface(to)));
    window
}

/// As `many_pads`, with a picker in place of each pad: field, brightness and alpha.
pub(super) fn many_pickers(count: usize) -> Window {
    use qtable_engine::model::{
        ColourControl, ColourModel, ColourSize, FieldKey, JointControl, JointKind,
    };
    let kind = JointKind::Colour(ColourControl {
        model: ColourModel::Rgb,
        ..ColourControl::new(ColourSize::Picker)
    });
    many_pads(count, |_, pad| {
        let mut field = pad.fields[0].clone();
        field.joint = None;
        pad.fields = (["r", "g", "b", "a"].into_iter())
            .map(|key| {
                field.key = FieldKey(key.into());
                field.range = Some([0.0, 1.0]);
                field.clone()
            })
            .collect();
        pad.fields[0].joint = Some(JointControl::new(kind, 4));
    })
}

/// A Surface of nothing but `count` pads without a path.
pub(super) fn many_pads(
    count: usize,
    each: impl Fn(usize, &mut qtable_engine::model::ParameterDef),
) -> Window {
    use qtable_engine::model::{DeviceId, EntryKey};
    let project = {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let project = qtable_engine::file::load(root.join(LANES)).unwrap();
        let mut project = crate::inspector::lane_kind::tests::placed(project, Vec::new());
        let definition = project.definition_of_mut(DeviceId(1)).unwrap();
        let mut pads = definition.parameters.iter();
        let pad = pads.find(|p| p.key.0 == "position").unwrap().clone();
        definition.events.clear();
        definition.parameters = (0..count)
            .map(|at| {
                let mut pad = pad.clone();
                pad.key = EntryKey(format!("pad{at}"));
                pad.name = format!("Pad {}", at + 1);
                each(at, &mut pad);
                pad
            })
            .collect();
        for track in &mut project.tracks {
            for device in &mut track.devices {
                device.expanded = false;
                if let Some(mut surface) = device.surface_view_mut(&mut project.definitions) {
                    surface.instance_mut().values = Default::default();
                }
            }
            track.slots.iter_mut().for_each(|slot| slot.clip = None);
        }
        project
    };
    let track = project.tracks[0].id;
    let mut app = App::new(Engine::new(project).unwrap(), "120.00".into(), None);
    act(&mut app, Grid::SelectTrack(track, false));
    let devices = crate::detail_switch::View::Devices;
    boxes::send(&mut app, Message::ShowDetailView(devices));
    shown(app)
}

fn coloured(points: Vec<qtable_engine::model::Breakpoint>, count: usize) -> App {
    use crate::inspector::lane_kind::tests::glowing;
    let form = (qtable_engine::model::ColourModel::Rgb, count);
    with_lane(|project| glowing(project, form, points))
}

/// The colour's lane, with a point chosen or with the playhead in its first fade.
fn clip_colour(point: Option<usize>) -> Window {
    use crate::inspector::lane_kind::tests::{glow, red_orange_blue};
    let mut window = shown(on_lane(coloured(red_orange_blue(), 3), glow("r"), point));
    if point.is_none() {
        in_fade(&mut window.app);
    }
    window
}

fn in_fade(app: &mut App) {
    use crate::inspector::lane_kind::tests::glow;
    let (track, _) = first_clip(app);
    let held = [(glow("r"), 1.0), (glow("g"), 0.47), (glow("b"), 0.0)];
    follow(app, track, held);
}

/// Playing, once a hand has made it green.
fn clip_colour_overridden() -> Window {
    let mut window = clip_colour(None);
    let taken = [0.1, 0.9, 0.3];
    for (value, taken) in window.app.snapshot.automation.iter_mut().zip(taken) {
        value.clip = Some(value.value);
        value.value = taken;
        value.state = AutomationState::Overridden;
    }
    event_editor::reconcile(&mut window.app);
    window
}

fn clip_colour_overview() -> Window {
    use crate::inspector::lane_kind::tests::red_orange_blue;
    let mut app = coloured(red_orange_blue(), 3);
    let (track, slot) = first_clip(&app);
    let choose = Inspector::ChooseTab(track, slot, lane_view::EditorTab::Overview);
    boxes::send(&mut app, Message::Inspector(choose));
    let mut window = shown(app);
    in_fade(&mut window.app);
    window
}

/// The four fades from red to blue by way of the hues, each after a cut, with an alpha that is sent.
fn clip_colour_fades() -> Window {
    use crate::inspector::lane_kind::tests::{glow, lit};
    use qtable_engine::model::Way;
    let ways = [Way::Plain, Way::Rgb, Way::WheelShort, Way::WheelLong];
    let fades = ways.into_iter().zip(0..).flat_map(|(way, at)| {
        let from = lit(at * 960, [20.0, 1.0, 1.0, 1.0], way);
        [
            from,
            lit((at + 1) * 960, [260.0, 0.8, 0.9, 0.4], Way::Plain),
        ]
    });
    shown(on_lane(coloured(fades.collect(), 4), glow("r"), [4]))
}

/// A low lane's picker, opened from its bar.
fn clip_colour_popup() -> Window {
    let mut window = clip_colour(Some(4)).sized(Size::new(1180.0, 350.0));
    let (track, slot) = first_clip(&window.app);
    let owner = crate::control_focus::ControlOwner::ClipSlot(track, slot);
    let clip = crate::control_focus::View::Clip;
    let bar = crate::drafts::ControlId::action(clip, lane_view::picker::BAR, owner);
    let at = window.bounds(bar).center();
    window.click(at);
    window
}

/// The picker on the face, with the route of the clip that drives it.
fn face_colour_playing() -> Window {
    use crate::inspector::lane_kind::tests::{glowing, red_orange_blue};
    use qtable_engine::model::{ColourControl, ColourModel, ColourSize, DeviceId, JointKind};
    let model = ColourModel::Rgb;
    let mut app = with_lane(|project| {
        let mut project = glowing(project, (model, 3), red_orange_blue());
        let definition = project.definition_of_mut(DeviceId(1)).unwrap();
        let joint = definition.parameters[0].fields[0].joint.as_mut().unwrap();
        let size = ColourSize::Picker;
        joint.kind = JointKind::Colour(ColourControl {
            model,
            ..ColourControl::new(size)
        });
        project
    });
    let devices = crate::detail_switch::View::Devices;
    boxes::send(&mut app, Message::ShowDetailView(devices));
    let mut window = shown(app);
    in_fade(&mut window.app);
    window
}

const TALLER: Size = Size::new(1400.0, 900.0);

/// The lane of a colour in one argument, with a point chosen: its picker has alpha.
fn clip_one_colour(value_type: FieldType) -> Window {
    use crate::inspector::lane_kind::tests::{glow, red_orange_blue};
    let app = with_whole_colour(value_type, red_orange_blue());
    shown(on_lane(app, glow("r"), [4]))
}

fn with_whole_colour(value_type: FieldType, points: Vec<qtable_engine::model::Breakpoint>) -> App {
    use crate::inspector::lane_kind::tests::glowing_whole;
    with_lane(|project| glowing_whole(project, value_type, points))
}

/// The definition editor and the face of a colour in one argument.
fn face_one_colour(value_type: FieldType) -> Window {
    use crate::device_chain::Action;
    use crate::device_chain::surface_face as face;
    use qtable_engine::model::{DeviceId, FieldKey};
    let mut app = with_whole_colour(value_type, Vec::new());
    let devices = crate::detail_switch::View::Devices;
    boxes::send(&mut app, Message::ShowDetailView(devices));
    let device = DeviceId(1);
    let expanded = true;
    edit(
        &mut app,
        ProjectEdit::SetDeviceExpanded { device, expanded },
    );
    let entry = qtable_engine::model::EntryKey("glow".into());
    let part = face::display::Part::Argument(FieldKey("r".into()));
    for action in [
        face::Action::Select(device, entry),
        face::Action::SelectPart(device, part),
    ] {
        boxes::send(&mut app, Message::Device(Action::Surface(action)));
    }
    shown(app).sized(WIDE)
}

/// An event's colour on its face: its hex text, over the colour.
fn face_event_colour() -> Window {
    use crate::inspector::hit_colour::tests::hit_with_colour;
    let mut app = hit_with_colour("#FF8800");
    let devices = crate::detail_switch::View::Devices;
    boxes::send(&mut app, Message::ShowDetailView(devices));
    let device = app.project().tracks[0].devices[0].id;
    let field = {
        let definition = app.project().definition_of(device).unwrap();
        let event = &definition.events[0];
        (event.key.clone(), event.fields[0].key.clone())
    };
    let key = crate::device_chain::surface_face::FaceField {
        device,
        entry: field.0,
        field: field.1,
        parameter: false,
    };
    use crate::device_chain::surface_face::Action;
    for action in [
        Action::Exact(key.clone(), "#FF8800".into()),
        Action::CommitExact(key),
    ] {
        let action = crate::device_chain::Action::Surface(action);
        boxes::send(&mut app, Message::Device(action));
    }
    shown(app)
}

/// A hit whose argument is a colour: a swatch beside its hex text.
fn clip_hit_colour() -> Window {
    use crate::inspector::hit_colour::tests::hit_with_colour;
    shown(hit_with_colour("#FF8800")).sized(TALLER)
}

fn clip_hit_colour_popup() -> Window {
    let mut window = clip_hit_colour();
    let at = window.bounds(crate::inspector::hit_colour::tests::bar());
    window.click(at.center());
    window
}

fn clip_colour_empty() -> Window {
    use crate::inspector::lane_kind::tests::glow;
    shown(on_lane(coloured(Vec::new(), 3), glow("r"), None))
}

/// A clip with a lane of a span: a window that opens, slides, narrows to nothing and opens again.
fn spanned(points: Vec<qtable_engine::model::Breakpoint>) -> App {
    with_lane(|project| crate::inspector::lane_kind::tests::spanned(project, points))
}

/// Its Envelopes tab, with a point chosen or with the playhead in the second stretch.
pub(super) fn clip_span(point: Option<usize>) -> Window {
    use crate::inspector::lane_kind::tests::{opening, place};
    let mut window = shown(on_lane(spanned(opening()), place("x"), point));
    if point.is_none() {
        in_window(&mut window.app);
    }
    window
}

fn in_window(app: &mut App) {
    use crate::inspector::lane_kind::tests::place;
    let (track, _) = first_clip(app);
    follow(app, track, [(place("x"), 35.0), (place("y"), 82.5)]);
}

/// Playing, once a hand has taken both ends.
fn clip_span_overridden() -> Window {
    let mut window = clip_span(None);
    let taken = [10.0, 45.0];
    for (value, taken) in window.app.snapshot.automation.iter_mut().zip(taken) {
        value.clip = Some(value.value);
        value.value = taken;
        value.state = AutomationState::Overridden;
    }
    event_editor::reconcile(&mut window.app);
    window
}

fn clip_span_empty() -> Window {
    use crate::inspector::lane_kind::tests::place;
    shown(on_lane(spanned(Vec::new()), place("x"), None))
}

fn clip_span_overview() -> Window {
    use crate::inspector::lane_kind::tests::opening;
    span_in_overview(spanned(opening()))
}

/// The lane with a loop of its own, of three beats.
fn clip_span_unlinked() -> Window {
    use crate::inspector::lane_kind::tests::{opening, place, spanned};
    use qtable_engine::model::{Lane, region::Region};
    span_in_overview(with_lane(|project| {
        let mut project = spanned(project, opening());
        let lanes = project.tracks.iter_mut().flat_map(|track| &mut track.slots);
        let lanes = lanes.filter_map(|slot| slot.clip.as_mut());
        for lane in lanes.flat_map(|clip| &mut clip.lanes) {
            if let Lane::Envelope(envelope) = lane
                && envelope.target == place("x")
            {
                envelope.region = Some(Region {
                    start: BeatTime(0),
                    end: BeatTime(3840),
                    loop_start: BeatTime(0),
                    loop_end: BeatTime(2880),
                    looping: true,
                });
            }
        }
        project
    }))
}

fn span_in_overview(mut app: App) -> Window {
    let (track, slot) = first_clip(&app);
    let choose = Inspector::ChooseTab(track, slot, lane_view::EditorTab::Overview);
    boxes::send(&mut app, Message::Inspector(choose));
    let mut window = shown(app);
    in_window(&mut window.app);
    window
}

fn clip_place_overview() -> Window {
    let mut app = placed();
    let (track, slot) = first_clip(&app);
    let choose = Inspector::ChooseTab(track, slot, lane_view::EditorTab::Overview);
    boxes::send(&mut app, Message::Inspector(choose));
    let mut window = shown(app);
    at_place(&mut window.app, track);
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

/// The open editor with the second argument of its message selected, and its cell with it.
pub(super) fn surface_argument() -> Window {
    use crate::device_chain::surface_face::{Action, display::Part};
    let (mut app, device) = surface_of_two_arguments();
    let expanded = true;
    edit(
        &mut app,
        ProjectEdit::SetDeviceExpanded { device, expanded },
    );
    let surface = app.project().device(device).unwrap().1;
    let surface = surface.surface_view(&app.project().definitions).unwrap();
    let entry = surface.parameters()[0].clone();
    for action in [
        Action::Select(device, entry.key),
        Action::SelectPart(device, Part::Argument(entry.fields[1].key.clone())),
    ] {
        let action = crate::device_chain::Action::Surface(action);
        boxes::send(&mut app, Message::Device(action));
    }
    shown(app).sized(WIDE)
}

/// The same editor, with the keys in the argument's Default.
pub(super) fn surface_field() -> Window {
    let mut window = surface_argument();
    let field = surface_default(&window.app);
    let bounds = window.bounds(field);
    window.click(bounds.center());
    window
}

/// The Default field of the selected argument.
pub(super) fn surface_default(app: &App) -> crate::drafts::ControlId {
    use crate::control_focus::View;
    use crate::drafts::{DefinitionField, SurfaceField};
    let device = app.project().tracks[0].devices[0].id;
    let field = SurfaceField::Definition(1, DefinitionField::Default);
    crate::drafts::ControlId::field(View::Track, crate::drafts::DraftKey::Surface(device, field))
}

/// A closed Surface whose first parameter is an XY pad, as high as the face has room for, with the pad's message
/// on its line.
pub(super) fn surface_of_two_arguments() -> (App, qtable_engine::model::DeviceId) {
    let mut app = chain_of("../../examples/xy-colour-span.qtable");
    let device = &app.project().tracks[0].devices[0];
    let (device, surface) = (device.id, device.surface_view(&app.project().definitions));
    let pad = surface.unwrap().parameters()[0].key.clone();
    let touched = crate::device_chain::foot_line::Touched::Entry(pad);
    app.device_chain.touched.insert(device, touched);
    (app, device)
}

/// The open Particles editor with an argument of its Update message chosen.
pub(super) fn particles_argument() -> Window {
    use crate::device_chain::particles_face::{Action, messages::Part};
    let mut app = boxes::particles();
    let device = app.project().tracks[0].devices[0].id;
    let output = qtable_engine::model::ParticleOutput::Update;
    let action = Action::Choose(device, output, Part::Argument(1));
    let action = crate::device_chain::Action::Particles(action);
    boxes::send(&mut app, Message::Device(action));
    shown(app).sized(WIDE)
}

/// Just after + Var: its braces flash in the Target Path, and its settings are open.
fn surface_variable_added() -> Window {
    use crate::device_chain::surface_face::{Action, update};
    let (mut app, device) = surface_of_two_arguments();
    crate::device_chain::press_fold(&mut app, device);
    let _ = update(&mut app, Action::AddVariable(device));
    // Lit however long the picture takes.
    let placed = app.device_chain.placed.as_mut().unwrap();
    placed.at += std::time::Duration::from_secs(3600);
    shown(app).sized(WIDE)
}

/// Just after Swatch was chosen for a new parameter's one value: the two it added flash.
fn surface_values_added() -> Window {
    use crate::device_chain::surface_face::{Action, update};
    use qtable_engine::edit::DefinitionEdit;
    use qtable_engine::model::{ColourControl, ColourSize, JointKind};
    let (mut app, device) = surface_of_two_arguments();
    crate::device_chain::press_fold(&mut app, device);
    let _ = update(&mut app, Action::Add(device, true));
    let surface = app.project().device(device).unwrap().1;
    let surface = surface.surface_view(&app.project().definitions).unwrap();
    let new = surface.parameters().last().unwrap();
    let edit = DefinitionEdit::MakeFieldJoint {
        entry: new.key.clone(),
        field: new.fields[0].key.clone(),
        kind: JointKind::Colour(ColourControl::new(ColourSize::Swatch)),
    };
    let _ = update(&mut app, Action::Definition(device, edit));
    // Lit however long the picture takes.
    let placed = app.device_chain.placed.as_mut().unwrap();
    placed.at += std::time::Duration::from_secs(3600);
    shown(app).sized(WIDE)
}

/// The Control menu of a new parameter's value, open.
fn surface_control_menu() -> Window {
    use crate::device_chain::surface_face::{Action, display::Part, update};
    use crate::drafts::{ControlId, DefinitionField, DraftKey, SurfaceField};
    let (mut app, device) = surface_of_two_arguments();
    crate::device_chain::press_fold(&mut app, device);
    let _ = update(&mut app, Action::Add(device, true));
    let surface = app.project().device(device).unwrap().1;
    let surface = surface.surface_view(&app.project().definitions).unwrap();
    let value = surface.parameters().last().unwrap().fields[0].key.clone();
    let _ = update(&mut app, Action::SelectPart(device, Part::Argument(value)));
    let mut window = shown(app).sized(WIDE);
    let name = SurfaceField::Definition(0, DefinitionField::Name);
    let name = DraftKey::Surface(device, name);
    let control = ControlId::field_action(crate::control_focus::View::Track, name, "control");
    let face = window.bounds(control).center();
    hold(&mut window, face, face);
    let release = mouse::Event::ButtonReleased(mouse::Button::Left);
    window.event(Event::Mouse(release));
    window.pointer_drawn = true;
    window
}

/// + Param's list, open under it.
fn surface_add_menu() -> Window {
    use crate::control_focus::{ControlOwner, View};
    let (mut app, device) = surface_of_two_arguments();
    crate::device_chain::press_fold(&mut app, device);
    let mut window = shown(app).sized(WIDE);
    let owner = ControlOwner::Device(device);
    let button = crate::drafts::ControlId::action(View::Track, "target-add-parameter", owner);
    let button = window.bounds(button);
    window.click(Point::new(button.x + button.width - 6.0, button.center_y()));
    window.pointer_drawn = true;
    window
}

/// A shipped Resolume preset, open.
fn resolume(name: &str) -> Window {
    let mut app = chain_of("../../examples/grid-demo.qtable");
    let track = clip_tracks(&app)[0];
    let device = crate::device_chain::capture::shipped_in(&mut app, track, ("Resolume", name));
    crate::device_chain::press_fold(&mut app, device);
    shown(app).sized(WIDE)
}

fn triggers() -> Window {
    shown(chain_of("../../examples/triggers.qtable"))
}

/// Wide enough for the whole of a long chain.
/// Too low for two rows, and too narrow for the control beside them.
const LOW: Size = Size::new(1180.0, 420.0);
const SLIM: Size = Size::new(640.0, 760.0);
const WIDE: Size = Size::new(1900.0, 900.0);
/// The least the app's window may be.
const LEAST: Size = Size::new(
    crate::dividers::MIN_WINDOW_WIDTH,
    crate::dividers::MIN_WINDOW_HEIGHT,
);

/// Every size of pad an event has, with a short name, a long one, and the mark of a variable; then the
/// tall rows of a short list of triggers.
fn pads() -> App {
    use qtable_engine::edit::{
        DefinitionEdit, FieldVariable, NewTriggerRow, SurfaceEdit, TriggersEdit,
    };
    use qtable_engine::model::{OscAddress, VariableValues};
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

/// A short list of triggers whose last two rows fire when the track stops, one with a note of its own, and
/// the device.
fn on_stop(expanded: bool) -> (Window, qtable_engine::model::DeviceId) {
    use qtable_engine::edit::{MappingEdit, NewTriggerRow, TriggersEdit};
    use qtable_engine::model::{ControlRef, EntryKey, EventRef, MidiMessage, MidiSource, Source};
    let mut app = demo();
    let track = clip_tracks(&app)[0];
    let (kind, at) = (NewDevice::Triggers, None);
    edit(&mut app, ProjectEdit::AddDevice { track, kind, at });
    let device = app.project().track(track).unwrap().devices.last();
    let device = device.unwrap().id;
    edit(
        &mut app,
        ProjectEdit::SetDeviceExpanded { device, expanded },
    );
    let row = |name: &str, text: &str| NewTriggerRow {
        name: name.into(),
        text: text.into(),
    };
    let rows = vec![
        row("House to half", "/house 0.5"),
        row("", "/cue/go 14"),
        row("Blackout", "abs /lx/blackout 1"),
        row("", "/house/lights/to/full/over/several/seconds 1.0 2000"),
    ];
    let mut change = |change| {
        let edit = ProjectEdit::EditTriggers {
            device,
            edit: change,
        };
        self::edit(&mut app, edit);
    };
    change(TriggersEdit::Add { before: None, rows });
    for row in ["t3", "t4"] {
        let row = EntryKey(row.into());
        change(TriggersEdit::SetOnStop { row, on: true });
    }
    for (note, key) in [(36, "t1"), (38, "t3")] {
        let key = EntryKey(key.into());
        let event = EventRef { device, key };
        let message = MidiMessage::Note(note);
        let mapping = MappingEdit::Add {
            source: Source::Midi(MidiSource {
                channel: 1,
                message,
            }),
            control: ControlRef::Event { track, event },
            min: 0.0,
            max: 1.0,
        };
        edit(&mut app, ProjectEdit::EditMapping(mapping));
    }
    act(&mut app, Grid::SelectTrack(track, false));
    let devices = crate::detail_switch::View::Devices;
    boxes::send(&mut app, Message::ShowDetailView(devices));
    (shown(app), device)
}

/// The menu of a marked row, Fire on Stop ticked in it.
fn on_stop_menu() -> Window {
    use crate::drafts::{ControlId, DraftKey, TriggersField};
    let (mut window, device) = on_stop(false);
    let pad = DraftKey::Triggers(device, TriggersField::Fire(2));
    let pad = ControlId::field_action(crate::control_focus::View::Track, pad, "fire");
    let at = window.bounds(pad).center();
    window.click_with(at, mouse::Button::Right);
    window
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

/// A Delivery between two Monitors, on a track with a Surface, some way into its work.
fn delivery_app(expanded: bool) -> (App, qtable_engine::model::DeviceId) {
    let mut app = chain_of("../../examples/xy-colour-span.qtable");
    let track = clip_tracks(&app)[0];
    let devices = &app.project().track(track).unwrap().devices;
    let (surface, rest) = devices.split_first().unwrap();
    let (surface, devices) = (surface.id, rest.iter().map(|d| d.id).collect::<Vec<_>>());
    if !devices.is_empty() {
        edit(&mut app, ProjectEdit::RemoveDevices { devices });
    }
    for kind in [NewDevice::Monitor, NewDevice::Delivery, NewDevice::Monitor] {
        let at = None;
        edit(&mut app, ProjectEdit::AddDevice { track, kind, at });
    }
    let devices = &app.project().track(track).unwrap().devices;
    let ids: Vec<_> = devices.iter().map(|device| device.id).collect();
    let device = ids[2];
    for id in ids {
        let fold = ProjectEdit::SetDeviceExpanded {
            device: id,
            expanded: expanded && id == device,
        };
        edit(&mut app, fold);
    }
    let resend = ProjectEdit::SetParameter {
        target: crate::device_chain::delivery_face::reference(
            track,
            device,
            qtable_engine::model::DeliveryParameter::Resend,
        )
        .parameter,
        values: vec![(qtable_engine::model::FieldKey("value".into()), 1.0)],
    };
    edit(&mut app, resend);
    let fill = crate::device_chain::foot_line::Touched::Entry;
    let surface_view = app.project().device(surface).unwrap().1;
    let pad = surface_view
        .surface_view(&app.project().definitions)
        .unwrap()
        .parameters()[0]
        .key
        .clone();
    app.device_chain.touched.insert(surface, fill(pad));
    let passed = qtable_engine::sent::Passing {
        address: "/pad/xy".into(),
        args: [0.42, 0.71].map(qtable_engine::sent::OscType::Float).into(),
        at: std::time::Instant::now(),
        source: qtable_engine::source::Source::Output(track),
    };
    let flow = qtable_engine::sent::Flow {
        came_in: 62,
        went_out: 9,
    };
    crate::device_chain::delivery_face::take(&mut app, device, Some(flow), &[passed]);
    (app, device)
}

fn delivery(expanded: bool) -> Window {
    shown(delivery_app(expanded).0).sized(WIDE)
}

/// Switched off, with Changes Only off.
fn delivery_off() -> Window {
    use crate::device_chain::delivery_face::reference;
    let (mut app, device) = delivery_app(true);
    let track = clip_tracks(&app)[0];
    let changes = reference(
        track,
        device,
        qtable_engine::model::DeliveryParameter::ChangesOnly,
    );
    let set = ProjectEdit::SetParameter {
        target: changes.parameter,
        values: vec![(changes.field, 0.0)],
    };
    edit(&mut app, set);
    let (devices, active) = (vec![device], false);
    edit(&mut app, ProjectEdit::SetDevicesActive { devices, active });
    shown(app).sized(WIDE)
}

/// In Map Mode, where what may be mapped is covered.
fn delivery_map() -> Window {
    let (mut app, _) = delivery_app(true);
    app.map_mode.on = true;
    shown(app).sized(WIDE)
}

/// A selected Particles and a Monitor before the set's own devices.
/// A Remap right of the Surface with the XY pad, with nothing chosen yet.
fn remap_after_a_pad(expanded: bool) -> (App, qtable_engine::model::DeviceId) {
    let mut app = chain_of("../../examples/xy-colour-span.qtable");
    let track = clip_tracks(&app)[0];
    let (kind, at) = (NewDevice::Remap, None);
    edit(&mut app, ProjectEdit::AddDevice { track, kind, at });
    let devices = &app.project().track(track).unwrap().devices;
    let (surface, device) = (devices[0].id, devices.last().unwrap().id);
    // The Monitor and the rest would push the Remap out of the picture.
    let between = devices.iter().map(|device| device.id);
    let devices: Vec<_> = between
        .filter(|id| ![surface, device].contains(id))
        .collect();
    if !devices.is_empty() {
        edit(&mut app, ProjectEdit::RemoveDevices { devices });
    }
    let shut = ProjectEdit::SetDeviceExpanded {
        device: surface,
        expanded: false,
    };
    edit(&mut app, shut);
    edit(
        &mut app,
        ProjectEdit::SetDeviceExpanded { device, expanded },
    );
    (app, device)
}

fn remap_new(expanded: bool) -> Window {
    shown(remap_after_a_pad(expanded).0).sized(WIDE)
}

/// The pad's place on its way to a screen of 1920 by 1080, whose top is 0.
fn remap(expanded: bool) -> Window {
    use qtable_engine::edit::{PickedNumber, RemapEdit};
    use qtable_engine::model::RemapType;
    let (mut app, device) = remap_after_a_pad(expanded);
    let number = |argument, name: &str| PickedNumber {
        argument,
        name: name.into(),
        range: Some([0.0, 1.0]),
        came: None,
    };
    let numbers = vec![number(1, "X"), number(2, "Y")];
    let messages = "/pad/xy".into();
    let pick = RemapEdit::Pick { messages, numbers };
    edit(&mut app, ProjectEdit::EditRemap { device, edit: pick });
    for (argument, typed) in [(1, [0.0, 1920.0]), (2, [1080.0, 0.0])] {
        let (_, remap) = crate::device_chain::remap_face::remap_of(app.project(), device).unwrap();
        let mut row = remap.row(argument).unwrap().clone();
        row.type_output(typed);
        row.as_type = RemapType::Int;
        let set = RemapEdit::SetRow { argument, row };
        edit(&mut app, ProjectEdit::EditRemap { device, edit: set });
    }
    remap_passed(&mut app, device, "/pad/xy", &[0.42, 0.71]);
    shown(app).sized(WIDE)
}

/// A Remap on `/freq`, of which nothing says the range; its Out End typed as `end`, where that is given.
fn remap_freq(expanded: bool, end: Option<f64>) -> Window {
    use qtable_engine::edit::{PickedNumber, RemapEdit};
    use qtable_engine::model::RangeEnd;
    let (mut app, device) = remap_after_a_pad(expanded);
    let number = PickedNumber {
        argument: 1,
        name: String::new(),
        range: None,
        came: Some(440.0),
    };
    let (messages, numbers) = ("/freq".into(), vec![number]);
    let pick = RemapEdit::Pick { messages, numbers };
    edit(&mut app, ProjectEdit::EditRemap { device, edit: pick });
    if let Some(end) = end {
        let (_, remap) = crate::device_chain::remap_face::remap_of(app.project(), device).unwrap();
        let mut row = remap.row(1).unwrap().clone();
        row.type_bound(RangeEnd::Max, end);
        let set = RemapEdit::SetRow { argument: 1, row };
        edit(&mut app, ProjectEdit::EditRemap { device, edit: set });
    }
    remap_passed(&mut app, device, "/freq", &[440.0]);
    shown(app).sized(WIDE)
}

/// `remap`, each number at an address of its own.
fn remap_split(expanded: bool) -> Window {
    use qtable_engine::edit::RemapEdit;
    let mut window = remap(expanded);
    let app = &mut window.app;
    let track = clip_tracks(app)[0];
    let devices = &app.project().track(track).unwrap().devices;
    let device = devices.last().unwrap().id;
    for (argument, address) in [(1, "/x"), (2, "/y")] {
        let (_, remap) = crate::device_chain::remap_face::remap_of(app.project(), device).unwrap();
        let mut row = remap.row(argument).unwrap().clone();
        row.address = address.into();
        let set = RemapEdit::SetRow { argument, row };
        edit(app, ProjectEdit::EditRemap { device, edit: set });
    }
    remap_passed(app, device, "/pad/xy", &[0.42, 0.71]);
    window
}

/// `remap`, sent to an address with a variable that may be `values`.
fn remap_send_as(expanded: bool, values: &str) -> Window {
    use qtable_engine::edit::RemapEdit;
    let mut window = remap(expanded);
    let app = &mut window.app;
    let track = clip_tracks(app)[0];
    let device = app
        .project()
        .track(track)
        .unwrap()
        .devices
        .last()
        .unwrap()
        .id;
    let values = qtable_engine::model::VariableValues::parse(values).unwrap();
    for change in [
        RemapEdit::SetSendAs("/{t}/layer/pos".into()),
        RemapEdit::SetVariableValues(values),
    ] {
        edit(
            app,
            ProjectEdit::EditRemap {
                device,
                edit: change,
            },
        );
    }
    remap_passed(app, device, "/pad/xy", &[0.42, 0.71]);
    window
}

/// Eight rows, more than show at once.
fn remap_many() -> Window {
    let (mut app, device) = remap_after_a_pad(true);
    for argument in 1..=8 {
        let edit_ = qtable_engine::edit::RemapEdit::AddRow(qtable_engine::edit::PickedNumber {
            argument,
            name: String::new(),
            range: None,
            came: Some(1.0),
        });
        edit(
            &mut app,
            ProjectEdit::EditRemap {
                device,
                edit: edit_,
            },
        );
    }
    let values: Vec<f32> = (0..8).map(|i| i as f32 / 7.0).collect();
    remap_passed(&mut app, device, "/bank/levels", &values);
    shown(app).sized(WIDE)
}

fn remap_passed(app: &mut App, device: qtable_engine::model::DeviceId, to: &str, sent: &[f32]) {
    let (track, _) = app.project().device(device).unwrap();
    let passed = qtable_engine::sent::Passing {
        address: to.into(),
        args: sent
            .iter()
            .map(|value| qtable_engine::sent::OscType::Float(*value))
            .collect(),
        at: std::time::Instant::now(),
        source: qtable_engine::source::Source::Output(track.id),
    };
    crate::device_chain::remap_face::pass(app, device, vec![passed]);
}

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

fn monitor_changed() -> Window {
    let mut app = demo();
    crate::sidebar::monitor::just_changed(&mut app);
    shown(app)
}

/// A right-click under the clips of a set with one scene.
fn menu_ground() -> Window {
    let mut window = shown(boxes::load("../../examples/modulators.qtable"));
    window.click_with(Point::new(620.0, 150.0), mouse::Button::Right);
    let target = window.app.menu_target();
    assert_eq!(target, Some(MenuTarget::Ground));
    window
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
pub(super) fn mixer_busy() -> Window {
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

/// Eight tracks and more, with Score on every strip: `meter_score::capture`'s scenes.
pub(super) fn mixer_score(scene: &str) -> Window {
    let mut app = demo();
    while clip_tracks(&app).len() < 8 {
        let name = "Strip".into();
        edit(&mut app, ProjectEdit::AddTrack { name });
    }
    let score = crate::meter_setting::MeterChoice::RasterScope;
    let _ = app.remote.set_meter(score);
    crate::meter_score::capture::hold(&mut app, scene);
    shown(app).sized(WIDE)
}

/// Eight strips of Address bands, two of whose addresses carry a colour.
fn mixer_bands() -> Window {
    let mut app = demo();
    while clip_tracks(&app).len() < 8 {
        let name = "Strip".into();
        edit(&mut app, ProjectEdit::AddTrack { name });
    }
    let _ = app
        .remote
        .set_meter(crate::meter_setting::MeterChoice::AddressBands);
    crate::meter_bands::capture::hold(&mut app, "colours");
    shown(app).sized(WIDE)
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

/// An app that takes OSC and serves no namespace beside an OSCQuery server, its row chosen.
fn browser_app(menu: bool) -> Window {
    let mut app = browser().app;
    app.chrome.info_open = true;
    crate::browser::receivers::capture::show_beside_a_server(&mut app, menu);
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

/// A Surface, and an LFO after it that moves its first `rows` controls, the set playing.
pub(super) fn lfo(rows: usize) -> Window {
    use crate::device_chain::lfo_face::tests::{Moved, moved};
    use qtable_engine::scheduler::{ModulatedValues, WavePlace};
    let Moved {
        mut window,
        lfo,
        controls,
        ..
    } = moved(rows.max(2), rows);
    let app = &mut window.app;
    for (at, target) in controls.iter().enumerate() {
        let target = target.clone();
        let values = vec![(target.field, 0.2 + 0.1 * at as f64)];
        let target = target.parameter;
        edit(app, ProjectEdit::SetParameter { target, values });
    }
    app.snapshot.playing = true;
    app.snapshot.waves = vec![WavePlace {
        device: lfo,
        place: 0.15,
    }];
    let moved = 0..controls[..rows].len();
    app.snapshot.modulated = ModulatedValues {
        fields: controls[..rows].into(),
        values: moved.map(|at| 0.35 + 0.1 * at as f64).collect(),
    };
    window.sized(WIDE)
}

/// The one the Mod tab is about: the key on its title is lit, and its second row, which has been clicked, is selected.
fn lfo_in_the_tab() -> Window {
    let mut window = lfo(2);
    let (lfo, row) = first_row(&window, 1);
    crate::sidebar::modulation::open(&mut window.app, lfo, Some(row));
    boxes::send(&mut window.app, Message::Tick);
    window
}

/// The menu of its first row.
fn lfo_row_menu() -> Window {
    let mut window = lfo(2);
    let (lfo, row) = first_row(&window, 0);
    let at = Point::new(560.0, 520.0);
    let target = MenuTarget::LfoRow(lfo, row);
    (window.app).open_overlay(Overlay::Context(OpenMenu { at, target }));
    window
}

fn first_row(window: &Window, place: usize) -> (qtable_engine::model::DeviceId, u32) {
    let (_, lfo) = window.app.project().modulators().next().unwrap();
    (lfo.id, lfo.kind.modulation()[place].id)
}

/// A click into the Depth of an LFO's first row.
fn lfo_depth() -> Window {
    let mut window = lfo(2);
    press_number(&mut window, View::Track, 0, |row| LfoField::Depth(row.id));
    window
}

/// Clicks into the number box in `view` that `field` names for the row at `place` of the set's first LFO.
pub(super) fn press_number(
    window: &mut Window,
    view: View,
    place: usize,
    field: fn(&qtable_engine::model::ModulationRow) -> LfoField,
) -> ControlId {
    let tracks = window.app.project().tracks.iter();
    let mut devices = tracks.flat_map(|track| track.devices.iter());
    let (device, row) = devices
        .find_map(|device| Some((device.id, device.kind.modulation().get(place)?)))
        .expect("a row");
    let key = DraftKey::Lfo(device, field(row));
    let control = ControlId::field(view, key);
    window.rest();
    let at = window.bounds(control).center();
    window.click(at);
    assert!(window.app.control_focus.has(control), "{control:?}");
    control
}

fn lfo_off() -> Window {
    let mut window = lfo(2);
    let app = &mut window.app;
    let device = app.project().modulators().next().unwrap().1.id;
    let active = false;
    edit(
        app,
        ProjectEdit::SetDevicesActive {
            devices: vec![device],
            active,
        },
    );
    app.snapshot.modulated = Default::default();
    window
}

/// The menu of a control's argument, with `count` modulators in the set.
fn lfo_menu(count: usize) -> Window {
    let mut window = lfo(1);
    let app = &mut window.app;
    let track = clip_tracks(app)[0];
    for _ in 1..count {
        let kind = NewDevice::Lfo;
        edit(
            app,
            ProjectEdit::AddDevice {
                track,
                kind,
                at: None,
            },
        );
    }
    let control = crate::device_chain::lfo_face::tests::controls_of(app)[1].clone();
    argument_menu(window, &control)
}

fn lfo_menu_pad() -> Window {
    use qtable_engine::edit::DefinitionEdit;
    use qtable_engine::model::{EntryKey, JointControl, JointKind};
    let (mut app, surface, controls) =
        crate::device_chain::lfo_face::tests::surface_with_numbers(2);
    let joint = DefinitionEdit::SetFieldJoint {
        entry: EntryKey(controls[0].parameter.key.0.clone()),
        field: controls[0].field.clone(),
        joint: Some(JointControl::new(JointKind::Xy, 2)),
    };
    crate::device_chain::lfo_face::tests::define(&mut app, surface, joint);
    let target = controls[1].clone();
    let kind = NewDevice::Lfo;
    edit(&mut app, ProjectEdit::AddModulator { target, kind });
    argument_menu(shown(app).sized(WIDE), &controls[0])
}

fn argument_menu(mut window: Window, control: &qtable_engine::model::FieldRef) -> Window {
    let entry = crate::info::EntryRef::Parameter(control.parameter.clone());
    let subject = crate::info::Subject::SurfaceField(entry, control.field.clone());
    let revision = window.app.engine.project_revision();
    let target = MenuTarget::Argument { subject, revision };
    let at = Point::new(260.0, 520.0);
    (window.app).open_overlay(Overlay::Context(OpenMenu { at, target }));
    window
}

/// The marks on the controls that modulators move.
mod moved {
    use super::{App, WIDE, Window, edit, shown};
    use crate::modulation_marks::tests as marks;
    use crate::sidebar::modulation::tests::rig;
    use iced::{Size, Vector};
    use qtable_engine::edit::{ModulationEdit, ProjectEdit};
    use qtable_engine::model::{FieldRef, NewDevice};
    use qtable_engine::scheduler::{AutomationState, AutomationValue, ModulatedValues};

    pub(super) enum State {
        Playing,
        Off,
        Held,
    }

    pub(super) fn every_kind(state: State) -> Window {
        let mut face = marks::every_kind();
        match state {
            State::Playing => {}
            State::Off => face.switch_off(),
            State::Held => face.play(false),
        }
        face.window
    }

    /// What the Info View and the foot line say of one end of a moved span.
    pub(super) fn told_of() -> Window {
        use crate::info::{EntryRef, Id, Subject};
        let mut face = marks::every_kind();
        let FieldRef { parameter, field } = face.control("Window Low");
        face.window.app.chrome.info_open = true;
        face.window.rest();
        let place = face.place("Window Low").center();
        face.window.click_with(place, iced::mouse::Button::Middle);
        let subject = Subject::SurfaceField(EntryRef::Parameter(parameter), field);
        face.window.app.info.show(Id::SurfaceParameter, subject);
        face.play(true);
        face.window
    }

    /// The menu of a moved pad.
    pub(super) fn menu() -> Window {
        let mut face = marks::every_kind();
        let place = face.place("Beam X").center();
        face.window.click_with(place, iced::mouse::Button::Right);
        face.play(true);
        face.window
    }

    /// The control that plays `name` dragged by so much and still held. What it is moved by goes on.
    pub(super) fn under_a_hand(name: &str, x: f32, y: f32) -> Window {
        let mut face = marks::every_kind();
        let from = face.place(name).center();
        face.hold(from, Vector::new(x, y));
        face.play(true);
        face.window
    }

    /// Each of `moved` told of at a place, and those of `led` with a clip's LED: the first follows it, and the
    /// others were taken from it.
    fn told(window: &mut Window, moved: &[(FieldRef, f64)], led: &[FieldRef]) {
        let app = &mut window.app;
        app.snapshot.playing = true;
        app.snapshot.modulated = ModulatedValues {
            fields: moved.iter().map(|(field, _)| field.clone()).collect(),
            values: moved.iter().map(|(_, value)| *value).collect(),
        };
        let led = led.iter().enumerate().map(|(at, field)| AutomationValue {
            field: field.clone(),
            value: 0.5,
            state: match at {
                0 => AutomationState::Following,
                _ => AutomationState::Overridden,
            },
            clip: None,
        });
        app.snapshot.automation = led.collect();
    }

    /// All that can stand on one control: an LED, the sine, the band and the line, the Mod tab's frame and the
    /// last hand's brackets.
    pub(super) fn together() -> Window {
        let mut rig = rig();
        let lfo = rig.lfo(rig.lights, &["Dimmer", "Beam X", "Beam Y", "Fan"]);
        for (name, value) in [("Beam X", 0.5), ("Beam Y", 0.5), ("Fan", 0.6)] {
            let FieldRef { parameter, field } = rig.target(name);
            let values = vec![(field, value)];
            let target = parameter;
            edit(rig.app(), ProjectEdit::SetParameter { target, values });
        }
        rig.select_device(lfo);
        rig.click_in_tab("hold");
        rig.click("LFO | Lights \u{b7} Dimmer");
        rig.press("Dimmer");
        let at = |name: &str, value: f64| (rig.target(name), value);
        let moved = [
            at("Dimmer", 0.6),
            at("Beam X", 0.65),
            at("Beam Y", 0.6),
            at("Fan", 0.7),
        ];
        let led = ["Dimmer", "Beam X", "Haze"].map(|name| rig.target(name));
        rig.window.resize(Size::new(1200.0, 760.0));
        rig.window.rest();
        told(&mut rig.window, &moved, &led);
        rig.window
    }

    /// Every control of the first track's device at `place` that can be moved, moved.
    pub(super) fn device_of(mut app: App, place: usize) -> Window {
        let project = app.project();
        let owner = project.clip_tracks().next().unwrap();
        let (track, device) = (owner.id, &owner.devices[place]);
        let targets: Vec<_> = (project.modulation_targets(owner, device).into_iter())
            .map(|(target, _)| target)
            .collect();
        let kind = NewDevice::Lfo;
        let at = None;
        edit(&mut app, ProjectEdit::AddDevice { track, kind, at });
        let device = app.project().modulators().next().unwrap().1.id;
        let rows = ModulationEdit::AddRows(targets.clone());
        edit(&mut app, ProjectEdit::EditModulation { device, edit: rows });
        let moved: Vec<_> = (targets.into_iter())
            .map(|target| {
                let field = app.project().field(&target).unwrap();
                let (value, spec) = (field.value, &field.spec);
                let on = value + 0.15 * (spec.max - spec.min).min(100.0);
                let stands = on.min(spec.max);
                (target, stands)
            })
            .collect();
        let mut window = shown(app).sized(WIDE);
        told(&mut window, &moved, &[]);
        window
    }
}

/// The left column's Mod tab, for each thing it can be about.
pub(super) mod mod_tab {
    use super::Window;
    use crate::sidebar::modulation::tests::{Rig, long, rig};
    use iced::Size;

    fn drawn(mut rig: Rig) -> Window {
        rig.window.resize(Size::new(1200.0, 760.0));
        rig.window.rest();
        rig.window
    }

    pub(in crate::theme_pictures) fn of_an_lfo() -> Window {
        let mut rig = rig();
        let lfo = rig.lfo(rig.lights, &["Dimmer", "Beam X", "Lamp 3"]);
        rig.press("Haze");
        rig.press("Fan");
        rig.select_device(lfo);
        rig.click("LFO | Lights \u{b7} Beam X");
        drawn(rig)
    }

    pub(super) fn of_an_opened_device() -> Window {
        let mut rig = rig();
        let lfo = rig.lfo(rig.lights, &["Dimmer"]);
        rig.select_device(lfo);
        rig.open("+LFO | All 8");
        rig.double_click("+LFO |   Lamp 3");
        rig.click("+LFO |   Lamp 5");
        drawn(rig)
    }

    pub(super) fn of_a_control() -> Window {
        let mut rig = rig();
        rig.lfo(rig.lights, &["Dimmer"]);
        rig.lfo(rig.lights, &["Haze"]);
        rig.lfo(rig.lamps, &["Lamp 1"]);
        rig.press("Dimmer");
        rig.click("LFO | Dimmer");
        drawn(rig)
    }

    pub(super) fn of_a_pad() -> Window {
        let mut rig = rig();
        rig.lfo(rig.lights, &["Beam X"]);
        rig.press("Beam X");
        drawn(rig)
    }

    pub(super) fn of_the_set() -> Window {
        let mut rig = rig();
        let lfo = rig.lfo(rig.lights, &["Dimmer", "Lamp 3"]);
        rig.lfo(rig.lights, &["Beam Y"]);
        rig.lfo(rig.lamps, &["Lamp 1", "Density"]);
        rig.switch_off(lfo, 2);
        rig.select_track(rig.lights);
        rig.click("Lights \u{b7} LFO | Lights \u{b7} Dimmer");
        drawn(rig)
    }

    pub(super) fn of_a_set_with_none() -> Window {
        drawn(rig())
    }

    /// Held on the LFO while another device is selected, with a filter typed.
    pub(super) fn of_a_filter() -> Window {
        let mut rig = rig();
        let lfo = rig.lfo(rig.lights, &["Dimmer", "Lamp 3"]);
        rig.select_device(lfo);
        rig.click_in_tab("hold");
        rig.press("Haze");
        rig.click_in_tab("filter");
        rig.window.type_text("lamp");
        drawn(rig)
    }

    pub(super) fn of_a_control_menu() -> Window {
        let mut rig = rig();
        rig.lfo(rig.lights, &["Dimmer"]);
        rig.window.resize(Size::new(1200.0, 760.0));
        let haze = rig.shown("Haze").center();
        rig.window.click_with(haze, iced::mouse::Button::Right);
        drawn(rig)
    }

    /// Two LFOs of one name on one control, as in an older set, about another that the second of them moves too.
    pub(super) fn of_twins() -> Window {
        let mut rig = rig();
        rig.lfo(rig.lights, &["Dimmer"]);
        let device = rig.lfo(rig.lights, &["Dimmer", "Haze"]);
        let name = "LFO".to_owned();
        rig.edit(qtable_engine::edit::ProjectEdit::RenameDevice { device, name });
        rig.press("Haze");
        rig.click("LFO 2 (Dimmer) | Haze");
        drawn(rig)
    }

    pub(super) fn of_a_row_to_add() -> Window {
        let mut rig = rig();
        let lfo = rig.lfo(rig.lights, &["Dimmer"]);
        rig.select_device(lfo);
        rig.click("+LFO | Haze");
        drawn(rig)
    }

    /// Command held over the control called `name`.
    pub(super) fn under_the_pointer(name: &str) -> Window {
        use crate::sidebar::modulation::pick_tests::{entry, kinds};
        let (mut rig, _) = kinds();
        rig.window.cursor = entry(&mut rig, name)[0].0.center();
        crate::sidebar::modulation::tests::command(&mut rig, true);
        rig.window.pointer_drawn = true;
        rig.window
    }

    /// In a window of the first size, with no room for the new LFO's editor and its face.
    pub(super) fn of_a_new_lfo() -> Window {
        let mut rig = rig();
        rig.window.resize(crate::dividers::DEFAULT_WINDOW);
        rig.press("Dimmer");
        rig.double_click("+New LFO | Dimmer");
        rig.window.rest();
        rig.window
    }

    pub(super) fn of_long_names() -> Window {
        drawn(long().0)
    }
}
