//! The view switch: it moves the Detail View between its clip and device sides and never
//! touches the selection.
use super::*;
use crate::grid;
use crate::selection::ColumnOwner;
use qtable_engine::edit::ProjectEdit;
use qtable_engine::engine::{Command, Engine};
use qtable_engine::model::{BeatTime, NewDevice, TrackId};

fn app() -> App {
    let mut app = App::new(
        Engine::new(crate::files::new_project()).unwrap(),
        "120".into(),
        None,
    );
    // A clip in slot 0 and a Surface on the track, so both sides have something to show.
    let track = app.project().tracks[0].id;
    crate::edit_actions::run_edit(
        &mut app,
        Command::Edit(ProjectEdit::CreateClip {
            track,
            slot: 0,
            length: BeatTime(960 * 4),
        }),
    );
    crate::edit_actions::run_edit(
        &mut app,
        Command::Edit(ProjectEdit::AddDevice {
            track,
            kind: NewDevice::Surface,
            at: None,
        }),
    );
    app
}

fn send(app: &mut App, message: Message) {
    let _ = crate::update::update(app, message);
}

fn grid(app: &mut App, action: grid::Action) {
    send(app, Message::Grid(action));
}

fn track(app: &App) -> TrackId {
    app.project().tracks[0].id
}

fn click(app: &mut App, view: View) {
    send(app, Message::ShowDetailView(view));
}

/// Everything about the selection the switch must leave alone.
fn selection_of(app: &App) -> impl PartialEq + std::fmt::Debug + use<> {
    let s = &app.selection;
    (
        s.clip,
        s.ghost_clip,
        s.scene,
        s.owner,
        s.cell,
        s.tracks.clone(),
        s.anchor,
        s.scenes.members.clone(),
    )
}

/// The one view whose toggle is lit, as the single orange frame used to say; `None` with none.
fn lit(slots: &Slots) -> Option<View> {
    match (slots.clip_toggle, slots.devices_toggle) {
        (Lit::On, Lit::Off) => Some(View::Clip),
        (Lit::Off, Lit::On) => Some(View::Devices),
        (Lit::Off, Lit::Off) => None,
        other => panic!("one view at most: {other:?}"),
    }
}

fn add_output(app: &mut App) -> TrackId {
    crate::edit_actions::run_edit(
        app,
        Command::Edit(ProjectEdit::AddOutput {
            name: "Stage".into(),
            host: "127.0.0.1".into(),
            port: 9000,
        }),
    );
    app.project().outputs[0].id
}

#[test]
fn the_switch_shows_a_clips_devices_and_back_without_changing_the_selection() {
    let mut app = app();
    let t = track(&app);
    grid(&mut app, grid::Action::Select(t, 0));
    assert_eq!(app.selection.inspector_tab, Tab::Clip);
    let before = selection_of(&app);

    click(&mut app, View::Devices);
    assert_eq!(app.selection.inspector_tab, Tab::Track);
    assert_eq!(selection_of(&app), before);
    // The chain shown belongs to the selected clip's track.
    assert_eq!(crate::device_chain::chain_track(&app), Some(t));
    assert!(crate::device_chain::shown(&app));

    click(&mut app, View::Clip);
    assert_eq!(app.selection.inspector_tab, Tab::Clip);
    assert_eq!(selection_of(&app), before);
    assert!(!crate::device_chain::shown(&app));
}

#[test]
fn a_click_opens_a_closed_detail_view_on_the_side_clicked() {
    for (view, tab) in [(View::Devices, Tab::Track), (View::Clip, Tab::Clip)] {
        let mut app = app();
        let t = track(&app);
        grid(&mut app, grid::Action::Select(t, 0));
        app.chrome.detail_open = false;
        click(&mut app, view);
        assert!(app.chrome.detail_open, "{view:?} opens the Detail View");
        assert_eq!(app.selection.inspector_tab, tab);
    }
}

#[test]
fn the_toggle_and_selecting_keep_choosing_the_view_as_before() {
    let mut app = app();
    let t = track(&app);
    grid(&mut app, grid::Action::Select(t, 0));
    click(&mut app, View::Devices);
    // Selecting a clip again goes back to the Clip view, as it always did.
    grid(&mut app, grid::Action::Select(t, 1));
    assert_eq!(app.selection.inspector_tab, Tab::Clip);
    // A header click shows the devices.
    grid(&mut app, grid::Action::SelectTrack(t, false));
    assert_eq!(app.selection.inspector_tab, Tab::Track);
    // The Detail View's own toggle neither changes the tab nor the selection.
    let before = selection_of(&app);
    send(
        &mut app,
        Message::ToggleRegion(crate::chrome::Region::Detail),
    );
    send(
        &mut app,
        Message::ToggleRegion(crate::chrome::Region::Detail),
    );
    assert_eq!(app.selection.inspector_tab, Tab::Track);
    assert_eq!(selection_of(&app), before);
}

#[test]
fn a_header_click_keeps_the_last_clip_in_the_clip_thumbnail_and_clip_view() {
    let mut app = app();
    let t = track(&app);
    grid(&mut app, grid::Action::Select(t, 0));
    assert!(matches!(slots(&app).clip, ClipFace::Clip { .. }));
    grid(&mut app, grid::Action::SelectTrack(t, false));
    let shown = slots(&app);
    assert!(
        matches!(shown.clip, ClipFace::Clip { .. }),
        "Live keeps its detail clip: {:?}",
        shown.clip
    );
    assert!(shown.clip_active);
    assert_eq!(lit(&shown), Some(View::Devices));
    let before = selection_of(&app);
    click(&mut app, View::Clip);
    assert_eq!(app.selection.inspector_tab, Tab::Clip);
    assert_eq!(app.selection.clip, None, "the header stays selected");
    assert_eq!(
        shown_clip(&app),
        Some(grid::Selection { track: t, slot: 0 })
    );
    assert_eq!(selection_of(&app), before);
    assert_eq!(lit(&slots(&app)), Some(View::Clip));
}

#[test]
fn an_empty_slot_draws_the_bare_well() {
    let mut app = app();
    let t = track(&app);
    grid(&mut app, grid::Action::Select(t, 3));
    assert_eq!(slots(&app).clip, ClipFace::Well);
}

#[test]
fn a_scene_sits_on_the_clip_side_and_the_device_side_shows_mains_chain() {
    let mut app = app();
    let scene = app.project().scenes[1].id;
    grid(&mut app, grid::Action::SelectScene(scene));
    let main = app.project().main.id;
    let shown = slots(&app);
    assert!(matches!(shown.clip, ClipFace::Scene(_)));
    assert!(shown.clip_active);
    assert_eq!(lit(&shown), Some(View::Clip));
    assert_eq!(crate::device_chain::chain_track(&app), Some(main));
    assert_eq!(shown.name, "Main");

    let before = selection_of(&app);
    click(&mut app, View::Devices);
    assert_eq!(app.selection.inspector_tab, Tab::Main);
    assert_eq!(selection_of(&app), before, "the scene stays selected");
    assert_eq!(lit(&slots(&app)), Some(View::Devices));
    assert!(matches!(slots(&app).clip, ClipFace::Scene(_)));
    assert!(
        slots(&app).clip_active,
        "Main's chain still leaves the scene to go back to"
    );

    click(&mut app, View::Clip);
    assert_eq!(app.selection.inspector_tab, Tab::Scene);
    assert_eq!(selection_of(&app), before);
}

#[test]
fn an_output_and_main_get_a_hatched_inert_clip_thumbnail_and_their_own_chain() {
    let mut app = app();
    let output = add_output(&mut app);
    grid(
        &mut app,
        grid::Action::SelectColumn(ColumnOwner::Track(output), None),
    );
    assert_eq!(app.selection.inspector_tab, Tab::Output);
    let shown = slots(&app);
    assert_eq!(shown.clip, ClipFace::Hatched);
    assert!(!shown.clip_active);
    assert_eq!(lit(&shown), Some(View::Devices));
    assert_eq!(shown.name, "Stage");
    // The click does nothing, even with the Detail View closed.
    app.chrome.detail_open = false;
    let before = selection_of(&app);
    click(&mut app, View::Clip);
    assert_eq!(app.selection.inspector_tab, Tab::Output);
    assert!(!app.chrome.detail_open);
    assert_eq!(selection_of(&app), before);
    // The device side keeps the output's own tab, and opens the Detail View.
    click(&mut app, View::Devices);
    assert_eq!(app.selection.inspector_tab, Tab::Output);
    assert!(app.chrome.detail_open);

    let main = app.project().main.id;
    grid(
        &mut app,
        grid::Action::SelectColumn(ColumnOwner::Track(main), None),
    );
    assert_eq!(app.selection.inspector_tab, Tab::Main);
    let shown = slots(&app);
    assert_eq!(shown.clip, ClipFace::Hatched);
    assert!(!shown.clip_active);
    assert_eq!(shown.name, "Main");
}

#[test]
fn the_orange_frame_marks_the_view_showing_and_neither_when_the_detail_view_is_closed() {
    let mut app = app();
    let t = track(&app);
    grid(&mut app, grid::Action::Select(t, 0));
    assert_eq!(lit(&slots(&app)), Some(View::Clip));
    click(&mut app, View::Devices);
    assert_eq!(lit(&slots(&app)), Some(View::Devices));
    send(
        &mut app,
        Message::ToggleRegion(crate::chrome::Region::Detail),
    );
    assert!(!app.chrome.detail_open);
    assert_eq!(lit(&slots(&app)), None);
}

#[test]
fn the_device_thumbnail_follows_the_chain_and_names_its_track() {
    let mut app = app();
    let t = track(&app);
    let name = app.project().track(t).unwrap().name.clone();
    grid(&mut app, grid::Action::Select(t, 0));
    let shown = slots(&app);
    assert!(matches!(&shown.devices, DeviceFace::Chain(blocks) if blocks.len() == 1));
    assert_eq!(shown.name, name);

    crate::edit_actions::run_edit(
        &mut app,
        Command::Edit(ProjectEdit::AddTrack {
            name: "Spare".into(),
        }),
    );
    let spare = app.project().tracks[1].id;
    grid(&mut app, grid::Action::Select(spare, 0));
    let shown = slots(&app);
    assert_eq!(shown.devices, DeviceFace::Empty, "a track with no devices");
    assert_eq!(shown.name, "Spare");
}

#[test]
fn with_nothing_selected_the_device_side_shows_no_track() {
    let mut app = app();
    let shown = slots(&app);
    assert_eq!(shown.clip, ClipFace::Well);
    assert_eq!(shown.devices, DeviceFace::Empty);
    assert_eq!(shown.name, "");
    click(&mut app, View::Devices);
    assert_eq!(app.selection.inspector_tab, Tab::Track);
    assert_eq!(app.selection.clip, None);
}

#[test]
fn the_view_decides_the_height_as_each_view_did_before() {
    let mut app = app();
    let t = track(&app);
    grid(&mut app, grid::Action::Select(t, 0));
    let clip_height = app
        .dividers
        .shown_detail_height(crate::device_chain::shown(&app));
    click(&mut app, View::Devices);
    let device_height = app
        .dividers
        .shown_detail_height(crate::device_chain::shown(&app));
    assert_eq!(
        device_height,
        Some(crate::style::detail::DEVICE_DETAIL_HEIGHT)
    );
    assert_ne!(clip_height, device_height);
}

#[test]
fn a_thumbnail_repaints_only_when_what_it_shows_changes() {
    let theme = crate::control::LIVE_DARK;
    let cached = Cached::<ClipFace>::default();
    let key = (ClipFace::Well, false, theme);
    assert!(cached.refresh(&key), "the first draw paints");
    for _ in 0..100 {
        assert!(!cached.refresh(&key), "an idle frame reuses the drawing");
    }
    assert!(
        cached.refresh(&(ClipFace::Well, true, theme)),
        "the frame lit"
    );
    assert!(
        cached.refresh(&(ClipFace::Hatched, true, theme)),
        "the face changed"
    );
    let other = crate::control::Theme {
        display_background: iced::Color::from_rgb(0.5, 0.5, 0.5),
        ..theme
    };
    assert!(
        cached.refresh(&(ClipFace::Hatched, true, other)),
        "the theme changed"
    );
    assert!(!cached.refresh(&(ClipFace::Hatched, true, other)));
}

// The clip drawing.

use super::clip::ClipPicture;
use crate::inspector::lane_model::tests::{mixed_project, track_event_rows_project};
use qtable_engine::model::{ClipId, Lane};

fn picture(project: &qtable_engine::model::Project) -> ClipPicture {
    ClipPicture::build(project, TrackId(1), project.clip(TrackId(1), 0).unwrap())
}

#[test]
fn hits_are_ticks_in_the_top_rows_one_row_per_event_lane_and_two_at_most() {
    // One event lane, three hits (at beats 1, 2 and 3 of a four-beat clip).
    let mut one = mixed_project();
    one.tracks[0].slots[0]
        .clip
        .as_mut()
        .unwrap()
        .lanes
        .retain(|lane| lane.envelope().is_none());
    let one = picture(&one);
    assert_eq!(one.tick_rows, 1);
    assert_eq!(one.hits, [(0.25, 0), (0.5, 0), (0.75, 0)]);

    // Three event lanes: the third shares the second row.
    let many = picture(&track_event_rows_project());
    assert_eq!(many.tick_rows, 2);
    assert!(many.hits.iter().any(|&(_, row)| row == 1));
    assert!(many.hits.iter().all(|&(_, row)| row < 2));
}

#[test]
fn envelopes_are_sampled_across_the_clip_scaled_to_their_argument_and_empty_ones_are_skipped() {
    let project = mixed_project();
    let shown = picture(&project);
    // The clip holds six envelope lanes; one (Position y) has no points yet.
    assert_eq!(shown.envelopes.len(), 5);
    // Opacity, the first: 0.2 at the start, 0.6 at the end, on a 0 to 1 range.
    let opacity = &shown.envelopes[0];
    assert_eq!(opacity.len(), super::clip::COLUMNS_FOR_TESTS);
    assert!((opacity[0] - 0.2).abs() < 0.02, "{}", opacity[0]);
    assert!((opacity[opacity.len() - 1] - 0.6).abs() < 0.02);
    // Steps, an Int on 0 to 8: 1 at the start, 6 at the middle.
    let steps = &shown.envelopes[1];
    assert!((steps[0] - 1.0 / 8.0).abs() < 0.02);
    assert!((steps[steps.len() / 2] - 6.0 / 8.0).abs() < 0.05);
    // A toggle reads 0 or 1.
    assert!(shown.envelopes[2].iter().all(|v| *v == 0.0 || *v == 1.0));
}

#[test]
fn a_controls_one_lane_draws_a_line_for_each_of_its_numbers() {
    use crate::inspector::lane_kind::tests::{at, placed};
    let points = vec![at(0, [0.0, 100.0]), at(3840, [100.0, 100.0])];
    let shown = picture(&placed(mixed_project(), points));
    assert_eq!(shown.envelopes.len(), 7);
    let (x, y) = (&shown.envelopes[5], &shown.envelopes[6]);
    assert!(x[0] < 0.02 && x.last().unwrap() > &0.98);
    assert!(y.iter().all(|v| *v == 1.0));
}

#[test]
fn a_clip_with_only_hits_or_only_envelopes_draws_only_those() {
    let mut hits_only = mixed_project();
    hits_only.tracks[0].slots[0]
        .clip
        .as_mut()
        .unwrap()
        .lanes
        .retain(|lane| lane.envelope().is_none());
    let hits_only = picture(&hits_only);
    assert!(hits_only.envelopes.is_empty() && !hits_only.hits.is_empty());

    let mut envelopes_only = mixed_project();
    let clip = envelopes_only.tracks[0].slots[0].clip.as_mut().unwrap();
    clip.events.clear();
    clip.lanes.retain(|lane| !matches!(lane, Lane::Events(_)));
    let envelopes_only = picture(&envelopes_only);
    assert!(envelopes_only.hits.is_empty());
    assert_eq!(
        envelopes_only.tick_rows, 0,
        "the envelopes take the rows' space"
    );
    assert_eq!(envelopes_only.envelopes.len(), 5);
}

#[test]
fn only_the_first_envelope_draws_at_full_strength() {
    assert_eq!(super::clip::envelope_alpha(0), 1.0);
    assert!(super::clip::envelope_alpha(1) < 1.0);
    assert_eq!(
        super::clip::envelope_alpha(1),
        super::clip::envelope_alpha(4)
    );
}

#[test]
fn the_envelope_area_starts_under_the_tick_rows_or_under_the_edge_without_hits() {
    let none = super::clip::envelope_top(0);
    let one = super::clip::envelope_top(1);
    let two = super::clip::envelope_top(2);
    assert!(none < one && one < two);
    // The two rows still leave the envelopes some height above the frame's lower edge.
    assert!(super::clip::envelope_height(2) >= 5.0);
    assert!(super::clip::envelope_height(0) > super::clip::envelope_height(2));
}

#[test]
fn the_playhead_follows_the_clip_only_while_it_plays() {
    let project = mixed_project();
    let shown = picture(&project);
    assert_eq!(shown.playhead(BeatTime(0)), Some(0.0));
    assert_eq!(shown.playhead(BeatTime(1920)), Some(0.5));
    assert_eq!(shown.playhead(BeatTime(99_999)), None, "outside the clip");

    let mut app = App::new(Engine::new(project).unwrap(), "120".into(), None);
    grid(&mut app, grid::Action::Select(TrackId(1), 0));
    let playhead = |app: &App| match slots(app).clip {
        ClipFace::Clip { playhead, .. } => playhead,
        other => panic!("{other:?}"),
    };
    assert_eq!(playhead(&app), None, "a stopped clip has no playhead");
    app.snapshot
        .clip_positions
        .push(qtable_engine::scheduler::ClipPosition {
            track: TrackId(1),
            clip: ClipId(1),
            position: BeatTime(960),
        });
    assert_eq!(playhead(&app), Some(0.25));
    // Another clip playing on that track doesn't count.
    app.snapshot.clip_positions[0].clip = ClipId(2);
    assert_eq!(playhead(&app), None);
}

#[test]
fn a_scene_draws_its_row_of_clips_in_track_order_with_dark_for_empty_slots() {
    let mut project = mixed_project();
    project
        .tracks
        .push(qtable_engine::model::Track::new(TrackId(2), "Empty", 1));
    let tiles = super::clip::scene_row(&project, project.scenes[0].id);
    assert_eq!(tiles.len(), 2);
    let colour = project.clip(TrackId(1), 0).unwrap().colour;
    assert_eq!(tiles[0], Some(crate::outputs::to_colour(colour)));
    assert_eq!(tiles[1], None);
    assert!(super::clip::scene_row(&project, qtable_engine::model::SceneId(99)).is_empty());
}

#[test]
fn an_idle_window_builds_no_picture_and_a_moving_playhead_never_repaints_the_cache() {
    let mut app = App::new(Engine::new(mixed_project()).unwrap(), "120".into(), None);
    grid(&mut app, grid::Action::Select(TrackId(1), 0));
    let first = slots(&app);
    for _ in 0..200 {
        let _ = slots(&app);
    }
    assert_eq!(
        app.detail_switch.built(),
        1,
        "one build however many frames"
    );

    // The playhead moves: the face changes, what the cache was drawn from doesn't.
    let theme = crate::control::LIVE_DARK;
    let cached = Cached::<ClipFace>::default();
    assert!(cached.refresh(&(first.clip.stable(), true, theme)));
    for ticks in (0..3840).step_by(40) {
        app.snapshot.clip_positions = vec![qtable_engine::scheduler::ClipPosition {
            track: TrackId(1),
            clip: ClipId(1),
            position: BeatTime(ticks),
        }];
        let face = slots(&app).clip;
        assert!(face.has_live());
        assert!(!cached.refresh(&(face.stable(), true, theme)), "at {ticks}");
    }
    assert_eq!(app.detail_switch.built(), 1);

    // An edit to the project, or another clip, builds a new picture and repaints.
    let revision = app.project_revision();
    crate::edit_actions::run_edit(
        &mut app,
        Command::Edit(ProjectEdit::SetClipLength {
            track: TrackId(1),
            slot: 0,
            length: BeatTime(1920),
        }),
    );
    assert_ne!(app.project_revision(), revision);
    let edited = slots(&app).clip;
    assert_eq!(app.detail_switch.built(), 2);
    assert!(cached.refresh(&(edited.stable(), true, theme)));
    assert_ne!(first.clip.stable(), edited.stable());
}

// The device drawing.

use super::devices::{Block, Inside, blocks, fills, layout, scale_cap};

fn chain_app() -> App {
    // The mixed project's track holds a Surface with events and parameters; add a Monitor.
    let mut app = App::new(Engine::new(mixed_project()).unwrap(), "120".into(), None);
    crate::edit_actions::run_edit(
        &mut app,
        Command::Edit(ProjectEdit::AddDevice {
            track: TrackId(1),
            kind: NewDevice::Monitor,
            at: None,
        }),
    );
    grid(&mut app, grid::Action::SelectTrack(TrackId(1), false));
    app
}

fn shown_blocks(app: &App) -> Vec<Block> {
    match slots(app).devices {
        DeviceFace::Chain(blocks) => blocks,
        DeviceFace::Empty => panic!("no chain"),
    }
}

#[test]
fn one_block_per_device_as_wide_in_proportion_as_the_real_one() {
    let app = chain_app();
    let devices = &app.project().track(TrackId(1)).unwrap().devices;
    assert_eq!(devices.len(), 2);
    let shown = shown_blocks(&app);
    assert_eq!(shown.len(), 2);
    for (block, device) in shown.iter().zip(devices) {
        assert_eq!(
            block.width,
            crate::device_chain::device_width(device, &app.project().definitions)
        );
    }
    // The Surface's face is wider than the collapsed Monitor, and so is its block.
    let placed = layout(&shown);
    let ratio = placed[0].1 / placed[1].1;
    let real = shown[0].width / shown[1].width;
    assert!(
        (ratio - real).abs() < 0.2 * real,
        "blocks {ratio:.2}:1, devices {real:.2}:1"
    );
    assert!(placed[0].1 > placed[1].1);
}

#[test]
fn a_surface_draws_columns_and_a_monitor_rows() {
    let app = chain_app();
    let shown = shown_blocks(&app);
    assert!(matches!(shown[0].inside, Inside::Columns(columns) if columns >= 2));
    assert_eq!(shown[1].inside, Inside::Rows);
}

#[test]
fn a_surface_with_nothing_to_show_draws_a_plain_block() {
    let mut app = App::new(
        Engine::new(crate::files::new_project()).unwrap(),
        "120".into(),
        None,
    );
    let track = app.project().tracks[0].id;
    crate::edit_actions::run_edit(
        &mut app,
        Command::Edit(ProjectEdit::AddDevice {
            track,
            kind: NewDevice::Surface,
            at: None,
        }),
    );
    grid(&mut app, grid::Action::SelectTrack(track, false));
    assert_eq!(shown_blocks(&app)[0].inside, Inside::Plain);
}

#[test]
fn a_device_that_is_off_draws_faded_and_a_selected_one_draws_blue() {
    let mut app = chain_app();
    let ids: Vec<_> = app
        .project()
        .track(TrackId(1))
        .unwrap()
        .devices
        .iter()
        .map(|device| device.id)
        .collect();
    let before = slots(&app);
    assert!(shown_blocks(&app).iter().all(|b| b.on && !b.selected));

    send(
        &mut app,
        Message::Device(crate::device_chain::Action::Toggle(ids[1])),
    );
    let shown = shown_blocks(&app);
    assert!(shown[0].on && !shown[1].on, "the second device is off");
    assert_ne!(slots(&app), before, "the thumbnail's key changes");

    send(
        &mut app,
        Message::Device(crate::device_chain::Action::Select(ids[0])),
    );
    let shown = shown_blocks(&app);
    assert!(shown[0].selected && !shown[1].selected);
}

#[test]
fn the_blocks_fit_the_well_with_a_gap_between_however_many_devices() {
    let block = |width| Block {
        width,
        on: true,
        selected: false,
        inside: Inside::Plain,
    };
    assert!(layout(&[]).is_empty());
    for count in [1, 2, 5, 12, 20] {
        let chain: Vec<_> = (0..count)
            .map(|i| block(120.0 + 40.0 * (i % 3) as f32))
            .collect();
        let placed = layout(&chain);
        assert_eq!(placed.len(), count);
        let (last_x, last_w) = placed[count - 1];
        assert!(
            last_x + last_w <= 68.5,
            "{count} devices end at {}",
            last_x + last_w
        );
        for pair in placed.windows(2) {
            assert!(
                pair[1].0 >= pair[0].0 + pair[0].1 + 1.0 - 0.01,
                "a gap between"
            );
        }
        // The gaps are the only thing between blocks, so a short row fills the well, unless the
        // height cap stops the scale first (one or two devices).
        if (3..6).contains(&count) {
            assert!(last_x + last_w > 66.0, "{count} devices fill the well");
        }
    }
    // A very wide device still leaves a narrow one its minimum.
    let placed = layout(&[block(3000.0), block(100.0)]);
    assert!(placed[1].1 >= 3.0);
}

#[test]
fn the_device_thumbnail_key_holds_still_while_nothing_it_shows_changes() {
    let app = chain_app();
    let theme = crate::control::LIVE_DARK;
    let cached = Cached::<DeviceFace>::default();
    assert!(cached.refresh(&(slots(&app).devices, true, theme)));
    for _ in 0..100 {
        assert!(!cached.refresh(&(slots(&app).devices, true, theme)));
    }
}

#[test]
fn a_block_shows_the_switch_as_playback_has_it_not_as_stored() {
    use qtable_engine::scheduler::{AutomationState, AutomationValue};
    let mut app = chain_app();
    let track = app.project().track(TrackId(1)).unwrap();
    let device = track.devices[0].clone();
    assert!(device.active, "stored on");
    let field = crate::device_chain::device_on_field(track.id, &device);
    // An envelope holds the Surface off while its stored switch stays on.
    app.snapshot.automation = vec![AutomationValue {
        field,
        value: 0.0,
        state: AutomationState::Following,
        clip: None,
    }];
    let shown = shown_blocks(&app);
    assert!(!shown[0].on, "the miniature dims as the device face does");
    assert!(
        shown[1].on,
        "a device nothing drives keeps its stored switch"
    );
}

#[test]
fn blocks_read_the_devices_and_the_selection_they_are_given() {
    let app = chain_app();
    let devices = &app.project().track(TrackId(1)).unwrap().devices;
    let picked = blocks(
        devices,
        &app.project().definitions,
        &[devices[1].id],
        |device| device.active,
    );
    assert!(!picked[0].selected && picked[1].selected);
}

fn block(width: f32, on: bool, inside: Inside) -> Block {
    Block {
        width,
        on,
        selected: false,
        inside,
    }
}

fn filled(blocks: &[Block]) -> Vec<super::devices::Fill> {
    fills(blocks, &crate::control::LIVE_DARK)
}

fn luminance(colour: iced::Color) -> f32 {
    colour.r + colour.g + colour.b
}

#[test]
fn a_block_has_a_body_lighter_than_the_well_and_a_title_edge_lighter_still() {
    let theme = crate::control::LIVE_DARK;
    let drawn = filled(&[block(240.0, true, Inside::Plain)]);
    let body = drawn[0];
    let title = drawn[1];
    // The body covers the block under its title edge, inset from the well's edge.
    assert!(body.x >= 2.0 && body.y >= 2.0 && body.height > title.height);
    assert_eq!(body.colour, theme.detail_view_background);
    assert_eq!(title.colour, theme.device_title_background);
    assert!(luminance(body.colour) > luminance(theme.chain_background) + 0.1);
    assert!(luminance(title.colour) > luminance(body.colour) + 0.1);
    // A device that is off keeps the tones, but fainter.
    let off = filled(&[block(240.0, false, Inside::Plain)]);
    assert!(
        off[0].colour.a < 1.0 && off.len() < drawn.len(),
        "no dot while off"
    );
}

#[test]
fn a_surface_draws_one_rule_between_each_pair_of_columns() {
    let theme = crate::control::LIVE_DARK;
    for columns in 1..=4 {
        let drawn = filled(&[block(240.0, true, Inside::Columns(columns))]);
        let rules: Vec<_> = drawn
            .iter()
            .filter(|fill| fill.colour == theme.chain_background)
            .collect();
        assert_eq!(rules.len(), columns - 1, "{columns} columns");
        assert!(rules.iter().all(|rule| rule.width == 1.0));
        // Each rule parts the body, below the title edge.
        let body = drawn[0];
        for rule in &rules {
            assert!(rule.x > body.x && rule.x < body.x + body.width);
            assert!(rule.y >= body.y + 3.0);
        }
    }
}

#[test]
fn the_columns_come_from_the_face_the_chain_lays_out() {
    let app = chain_app();
    let theme = crate::control::LIVE_DARK;
    let surface = &app.project().track(TrackId(1)).unwrap().devices[0];
    let columns = crate::device_chain::device_columns(surface, &app.project().definitions);
    assert!(
        columns >= 2,
        "the mixed project's Target has events and parameters"
    );
    let drawn = fills(&shown_blocks(&app), &theme);
    let rules = drawn
        .iter()
        .filter(|fill| fill.colour == theme.chain_background)
        .count();
    assert_eq!(rules, columns - 1);
}

#[test]
fn a_monitor_draws_light_rows_every_three_pixels() {
    let theme = crate::control::LIVE_DARK;
    let drawn = filled(&[block(120.0, true, Inside::Rows)]);
    let rows: Vec<_> = drawn
        .iter()
        .filter(|fill| fill.colour == theme.text_disabled)
        .collect();
    assert!(rows.len() >= 3, "{} rows", rows.len());
    assert!(rows.iter().all(|row| row.height == 1.0));
    for pair in rows.windows(2) {
        assert_eq!(pair[1].y - pair[0].y, 3.0);
    }
    assert!(luminance(rows[0].colour) > luminance(theme.detail_view_background));
}

#[test]
fn one_device_keeps_a_devices_proportions_instead_of_filling_the_well() {
    // The cap is the mockup's (h - 4) / 189 * 1.6 for the 18 px thumbnail.
    assert!((scale_cap() - 14.0 / 189.0 * 1.6).abs() < 1e-6);
    let placed = layout(&[block(250.0, true, Inside::Plain)]);
    assert!((placed[0].1 - 250.0 * scale_cap()).abs() < 1e-4);
    assert!(
        placed[0].1 < 40.0,
        "{} px wide, not the well's 68",
        placed[0].1
    );
    // Two devices that would fit at the cap are scaled alike, still not stretched.
    let placed = layout(&[
        block(120.0, true, Inside::Plain),
        block(120.0, true, Inside::Plain),
    ]);
    assert!((placed[0].1 - 120.0 * scale_cap()).abs() < 1e-4);
    // A long chain is limited by the well instead of the cap.
    let chain = vec![block(250.0, true, Inside::Plain); 6];
    let placed = layout(&chain);
    assert!(placed[0].1 < 250.0 * scale_cap());
    // The blocks are as tall as the cap says: the area's height, 14 px.
    assert_eq!(filled(&[block(250.0, true, Inside::Plain)])[0].height, 14.0);
}
