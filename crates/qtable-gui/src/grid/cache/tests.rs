use super::{LayoutCache, Names, OverlayKey, draw};
use crate::grid::{Cell, CellStatus, GAP, Grid, Selection};
use qtable_engine::model::{BeatTime, Clip, ClipId, Project, Track, TrackId};
use std::collections::HashMap;
use std::rc::Rc;

#[test]
fn layout_is_reused_until_an_edit_and_fold_changes_its_columns() {
    let cache = LayoutCache::default();
    let mut project = Project {
        tracks: vec![
            Track::new(TrackId(1), "A", 1),
            Track::new(TrackId(2), "B", 1),
        ],
        ..Project::default()
    };
    {
        let mut group = Track::new_group(TrackId(101), "Group", project.scenes.len());
        group.colour = qtable_engine::model::LIVE_CLIP_PALETTE[0];
        project.insert_group(group, &[TrackId(1), TrackId(2)]);
    }
    let first = cache.get(&project, 0);
    assert!(Rc::ptr_eq(&first, &cache.get(&project, 0)));
    // The group track and its two members.
    assert_eq!(first.columns.len(), 3);
    let group = project.group_tracks().next().unwrap().id;
    project[group].fold_state = true;
    let folded = cache.get(&project, 1);
    assert!(!Rc::ptr_eq(&first, &folded));
    assert_eq!(folded.columns.len(), 1);
    assert_eq!(folded.xs, vec![GAP]);
    assert_eq!(folded.columns[0].leaves, vec![1, 2]);
}

#[test]
fn layout_rebuilds_when_the_track_count_changes_under_a_stale_revision() {
    let cache = LayoutCache::default();
    let mut project = Project::default();
    project.tracks.push(Track::new(TrackId(1), "A", 1));
    let first = cache.get(&project, 7);
    assert_eq!(first.columns.len(), 1);
    project.tracks.push(Track::new(TrackId(2), "B", 1));
    let rebuilt = cache.get(&project, 7);
    assert!(!Rc::ptr_eq(&first, &rebuilt));
    assert_eq!(rebuilt.columns.len(), 2);
}

#[test]
fn overlay_reuses_idle_geometry_but_changes_for_blinks_progress_and_selection() {
    let mut project = Project::default();
    project.tracks.push(Track::new(TrackId(1), "Track", 1));
    project.tracks[0].slots[0].clip = Some(
        Clip::new(
            ClipId(1),
            "Clip",
            BeatTime(3840),
            qtable_engine::model::LIVE_CLIP_PALETTE[0],
        )
        .unwrap(),
    );
    let cache = LayoutCache::default();
    let mut grid = Grid {
        theme: crate::control::LIVE_DARK,
        drag: Default::default(),
        pointer: Default::default(),
        drag_viewport: Default::default(),
        rows_viewport: Default::default(),
        drag_h: 400.,
        shown: Default::default(),
        status_row: false,
        tracks: &project.tracks,
        scenes: &[],
        cells: vec![vec![Cell {
            clip: project.tracks[0].slots[0].clip.as_ref(),
            script: None,
            stop_button: true,
            status: CellStatus::Stopped,
            follow_queued: false,
            selected: false,
            ghost: false,
        }]],
        scene_stop: Vec::new(),
        pending_stop: vec![None],
        blink_on: true,
        selected_tracks: &[],
        moved: Default::default(),
        revision: 0,
        layout: cache.get(&project, 0),
        shift_down: false,
        selected: None,
        selected_clips: Vec::new(),
        selected_scene: None,
        owner: None,
        cell: None,
        focused: None,
        select_on_launch: true,
    };
    let stopped = OverlayKey::new(&grid);
    grid.scene_stop = vec![crate::scene_stop_feedback::Row {
        slot: 1,
        burst: true,
        pending_on: false,
    }];
    let burst = OverlayKey::new(&grid);
    assert_ne!(stopped, burst);
    grid.scene_stop[0].burst = false;
    grid.scene_stop[0].pending_on = true;
    let on = OverlayKey::new(&grid);
    assert_ne!(burst, on);
    grid.scene_stop[0].pending_on = false;
    assert_ne!(on, OverlayKey::new(&grid));
    grid.scene_stop.clear();
    grid.blink_on = false;
    assert_eq!(stopped, OverlayKey::new(&grid));
    grid.cells[0][0].status = CellStatus::Triggered;
    let triggered = OverlayKey::new(&grid);
    grid.blink_on = true;
    assert_ne!(triggered, OverlayKey::new(&grid));
    grid.cells[0][0].status = CellStatus::Stopped;
    grid.cells[0][0].follow_queued = true;
    let queued_on = OverlayKey::new(&grid);
    grid.blink_on = false;
    assert_ne!(queued_on, OverlayKey::new(&grid));
    grid.blink_on = true;
    grid.cells[0][0].follow_queued = false;
    grid.cells[0][0].status = CellStatus::Playing(0.25);
    let playing = OverlayKey::new(&grid);
    grid.cells[0][0].status = CellStatus::Playing(0.5);
    assert_ne!(playing, OverlayKey::new(&grid));
    let progressed = OverlayKey::new(&grid);
    grid.selected = Some(Selection {
        track: TrackId(1),
        slot: 0,
    });
    assert_ne!(progressed, OverlayKey::new(&grid));
    let selected = OverlayKey::new(&grid);
    grid.pending_stop[0] = Some(1);
    assert_ne!(selected, OverlayKey::new(&grid));
    let stopping = OverlayKey::new(&grid);
    grid.revision += 1;
    assert_ne!(stopping, OverlayKey::new(&grid));
}

#[test]
fn cached_names_keep_the_original_fitting_for_unicode_and_different_widths() {
    let names = Names::default();
    for text in ["", "A long clip name", "日本語 🎵 clip"] {
        for width in [0.0, 10.0, 70.0, 104.0] {
            let expected = draw::fit(text, width);
            assert_eq!(names.fit(text, width), expected);
            assert_eq!(names.fit(text, width), expected);
        }
    }
}

#[test]
fn cached_names_persist_across_frames_and_the_map_stays_bounded() {
    let names = Names::default();
    let labels: Vec<String> = (0..1000).map(|i| format!("Clip {i}")).collect();
    for _ in 0..2 {
        names.begin_frame();
        for label in &labels {
            names.fit(label, 40.0);
        }
    }
    // Once the bound follows the 1000 labels drawn, a repeat frame fits nothing new.
    let entries = names.fitted.borrow().entries;
    assert_eq!(entries, labels.len());
    names.begin_frame();
    for label in &labels {
        names.fit(label, 40.0);
    }
    assert_eq!(names.fitted.borrow().entries, entries);
    // Renamed clips pile up, but only to the bound, and the count stays truthful.
    for i in 0..10_000 {
        let text = format!("Renamed {i}");
        assert_eq!(names.fit(&text, 40.0), draw::fit(&text, 40.0));
        assert!(names.fitted.borrow().entries <= 4 * labels.len());
    }
    let recounted: usize = names
        .fitted
        .borrow()
        .by_text
        .values()
        .map(HashMap::len)
        .sum();
    assert_eq!(recounted, names.fitted.borrow().entries);
}

/// Manual probe: the per-edit cost of naming every clip of a 64 × 128 grid,
/// with the map emptied first (the old clear-on-revision) and kept (now).
#[test]
#[ignore = "manual large-grid performance probe"]
fn fitting_every_clip_name_after_an_edit_cold_versus_kept() {
    use std::time::Instant;
    let labels: Vec<String> = (0..64 * 128)
        .map(|i| format!("Performance clip {i}"))
        .collect();
    let pass = |names: &Names| {
        let started = Instant::now();
        for label in &labels {
            std::hint::black_box(names.fit(label, 104.0));
        }
        started.elapsed()
    };
    let names = Names::default();
    // The first frames fill the map and let the bound learn the label count.
    names.begin_frame();
    let cold = pass(&names);
    names.begin_frame();
    pass(&names);
    names.begin_frame();
    let kept = pass(&names);
    eprintln!("8192 labels per edit: {cold:?} re-fitted (old), {kept:?} kept (new)");
}

#[test]
fn scene_follow_pulse_changes_icon_and_cache_only_while_queued() {
    use super::MasterKey;
    use crate::grid::Master;
    use qtable_engine::model::SceneId;
    let source = SceneId(1);
    let destination = SceneId(2);
    let main_track = qtable_engine::model::Track::new_main(qtable_engine::model::TrackId(0));
    let mut master = Master {
        theme: crate::control::LIVE_DARK,
        width: crate::grid::MASTER_W,
        pointer: Default::default(),
        header_h: crate::grid::HEADER_H,
        shown: Default::default(),
        status_row: false,
        main: &main_track,
        clip: None,
        scenes: &[],
        selected_scene: None,
        selected_scenes: &[],
        owner: None,
        cell: None,
        last_triggered_scene: Some(source),
        queued_follow_scene: None,
        scene_follow: None,
        follow_enabled: true,
        blink_on: false,
        moved: Default::default(),
        revision: 0,
        focused: None,
        select_on_launch: true,
    };
    let idle = MasterKey::new(&master);
    master.blink_on = true;
    assert_eq!(idle, MasterKey::new(&master));
    let source_green = draw::scene_icon(&master, source);
    let idle_ink = draw::scene_icon(&master, destination);
    master.queued_follow_scene = Some(destination);
    assert_eq!(draw::scene_icon(&master, destination), source_green);
    let queued_on = MasterKey::new(&master);
    master.blink_on = false;
    assert_ne!(queued_on, MasterKey::new(&master));
    assert_eq!(
        draw::scene_icon(&master, destination),
        crate::control::LIVE_DARK.clip_text
    );
    assert_eq!(draw::scene_icon(&master, source), source_green);
    // Play Again pulses the same scene, overriding its steady green indicator.
    master.queued_follow_scene = Some(source);
    assert_eq!(
        draw::scene_icon(&master, source),
        crate::control::LIVE_DARK.clip_text
    );
    master.queued_follow_scene = None;
    assert_eq!(draw::scene_icon(&master, destination), idle_ink);
    assert_eq!(idle, MasterKey::new(&master));
}

/// The Mod tab turns to another modulator, or an LFO's switch follows its lane, with no edit to the set.
#[test]
fn a_sine_that_comes_or_goes_redraws_the_headers() {
    use crate::control::corner::Sine;
    let mut project = Project::default();
    project.tracks.push(Track::new(TrackId(1), "Track", 1));
    let state = super::GridState::default();
    let mut grid = crate::grid::test_support::grid(&project);
    let mut master = crate::grid::test_support::master(&project.main, &project.scenes);
    assert!(state.invalidate_base(&grid));
    assert!(!state.invalidate_base(&grid));
    for sine in [Sine::Moving, Sine::Off] {
        let still = super::MasterKey::new(&master);
        grid.moved = [(TrackId(1), sine)].into();
        master.moved = grid.moved.clone();
        assert!(state.invalidate_base(&grid));
        assert!(!state.invalidate_base(&grid));
        assert_ne!(super::MasterKey::new(&master), still);
    }
}

#[test]
fn scene_selection_members_invalidate_the_main_cache_without_a_project_edit() {
    let project = qtable_engine::model::Project::default();
    let mut master = crate::grid::test_support::master(&project.main, &project.scenes);
    let before = super::MasterKey::new(&master);
    master.selected_scenes = &[qtable_engine::model::SceneId(1)];
    assert_ne!(before, super::MasterKey::new(&master));
    let single = super::MasterKey::new(&master);
    master.selected_scenes = &[
        qtable_engine::model::SceneId(1),
        qtable_engine::model::SceneId(2),
    ];
    assert_ne!(single, super::MasterKey::new(&master));
}

/// Three scenes, the second with its follow action pending `progress` of the way through.
fn scenes() -> Vec<qtable_engine::model::Scene> {
    let mut project = qtable_engine::model::Project::default();
    while project.scenes.len() < 3 {
        let id = qtable_engine::model::SceneId(project.scenes.len() as u64 + 1);
        project.scenes.push(qtable_engine::model::Scene {
            id,
            name: String::new(),
            follow_actions: Default::default(),
            tempo: None,
            time_signature: None,
        });
    }
    project.scenes.truncate(3);
    project.scenes
}

#[test]
fn scene_follow_bar_runs_along_the_cell_bottom_in_the_fill_ink() {
    use crate::control::LIVE_DARK;
    use crate::grid::{CELL_H, GAP, HEADER_H, MASTER_W};
    let main = qtable_engine::model::Track::new_main(qtable_engine::model::TrackId(0));
    let scenes = scenes();
    let scene = scenes[1].id;
    let mut master = crate::grid::test_support::master(&main, &scenes);
    assert_eq!(draw::SceneBar::of(&master), None);
    master.scene_follow = Some((scene, 0.5));
    let bar = draw::SceneBar::of(&master).unwrap();
    let width = ((MASTER_W - GAP) * 0.5).floor();
    assert_eq!((bar.row, bar.width), (1, width as u32));
    // The slot bar's geometry: the cell's bottom 2 px, from its left edge.
    let cell_y = HEADER_H + CELL_H + GAP;
    assert_eq!(
        draw::progress_rect(bar.cell(&master), bar.width as f32 / (MASTER_W - GAP)),
        iced::Rectangle::new(
            iced::Point::new(0.0, cell_y + CELL_H - 2.0),
            iced::Size::new(width, 2.0)
        )
    );
    assert_eq!(bar.ink, LIVE_DARK.clip_text_light);
    // A selected scene's light fill takes the dark ink, as its text does.
    let selected = [scene];
    master.selected_scenes = &selected;
    assert_eq!(
        draw::scene_fill(&master, 1, scene),
        LIVE_DARK.selection_background
    );
    assert_eq!(
        draw::SceneBar::of(&master).unwrap().ink,
        LIVE_DARK.clip_text
    );
    master.scene_follow = Some((scene, 1.5));
    assert_eq!(
        draw::SceneBar::of(&master).unwrap().width,
        (MASTER_W - GAP) as u32
    );
    // Main's status row draws no bar.
    master.status_row = true;
    assert_eq!(draw::SceneBar::of(&master), None);
}

#[test]
fn scene_follow_bar_redraws_the_overlay_once_a_pixel_and_never_the_text_layer() {
    let main = qtable_engine::model::Track::new_main(qtable_engine::model::TrackId(0));
    let scenes = scenes();
    let mut master = crate::grid::test_support::master(&main, &scenes);
    let state = super::MasterState::default();
    let invalidate =
        |master: &crate::grid::Master<'_>| state.invalidate(master, draw::SceneBar::of(master));
    assert_eq!(invalidate(&master), (true, true));
    assert_eq!(invalidate(&master), (false, false));
    let px = 1.0 / (crate::grid::MASTER_W - crate::grid::GAP);
    master.scene_follow = Some((scenes[1].id, 0.0));
    assert_eq!(invalidate(&master), (false, true));
    // Less than a pixel on: nothing redraws.
    master.scene_follow = Some((scenes[1].id, px * 0.5));
    assert_eq!(invalidate(&master), (false, false));
    for step in 1..4 {
        master.scene_follow = Some((scenes[1].id, px * step as f32 + px * 0.1));
        assert_eq!(invalidate(&master), (false, true), "pixel {step}");
    }
    master.scene_follow = None;
    assert_eq!(invalidate(&master), (false, true));
    assert_eq!(invalidate(&master), (false, false));
}

/// A region `w` by `h` with its whole height for the slot rows and its whole width for the tracks.
fn shown(w: u16, h: u16) -> crate::grid::Shown {
    let size = iced::Size::new(f32::from(w), f32::from(h));
    crate::grid::Shown::new(size, size.height, size.width, crate::grid::HEADER_H)
}

/// iced's wgpu renderer clips a cached layer's text to the area visible when it uploads it, and
/// uploads again only when the drawing or its position changes. Growing the grid's region (a
/// taller window, a shorter Detail View) must therefore redraw the cached layers, or the rows it
/// exposes show their clips without names; a steady size keeps the cache.
#[test]
fn a_resized_grid_region_redraws_the_cached_text_layers() {
    let mut project = Project::default();
    project.tracks.push(Track::new(TrackId(1), "Track", 2));
    let mut grid = crate::grid::test_support::grid(&project);
    let state = super::GridState::default();
    grid.shown = shown(1400, 600);
    assert!(state.invalidate_base(&grid), "the first frame draws");
    assert!(
        !state.invalidate_base(&grid),
        "an unchanged frame reuses the layer"
    );
    grid.shown = shown(1400, 1000);
    assert!(state.invalidate_base(&grid), "a taller region redraws");
    assert!(!state.invalidate_base(&grid));
    grid.shown = shown(1800, 1000);
    assert!(state.invalidate_base(&grid), "a wider region redraws");
    assert!(!state.invalidate_base(&grid));
    // The same region with taller slot rows: a strip row unchecked, or Map Mode left.
    grid.shown = crate::grid::Shown::new(
        iced::Size::new(1800.0, 1000.0),
        1100.0,
        1800.0,
        crate::grid::HEADER_H,
    );
    assert!(state.invalidate_base(&grid), "taller slot rows redraw");
    let overlay = OverlayKey::new(&grid);
    grid.shown = shown(1800, 1200);
    assert_ne!(overlay, OverlayKey::new(&grid), "the overlay follows too");

    let master_state = super::MasterState::default();
    let mut master = crate::grid::test_support::master(&project.main, &project.scenes);
    master.shown = shown(1400, 600);
    let invalidate = |master: &crate::grid::Master<'_>| {
        master_state.invalidate(master, draw::SceneBar::of(master))
    };
    assert_eq!(invalidate(&master), (true, true));
    assert_eq!(invalidate(&master), (false, false));
    master.shown = shown(1400, 1000);
    assert_eq!(
        invalidate(&master),
        (true, true),
        "Main's scene names redraw"
    );
    assert_eq!(invalidate(&master), (false, false));
}

/// The theme is a value each canvas carries, so a cached layer that forgot it would keep the old
/// colours until something else moved.
#[test]
fn a_swapped_theme_redraws_every_cached_layer_once() {
    let mut project = Project::default();
    project.tracks.push(Track::new(TrackId(1), "Track", 2));
    let mut grid = crate::grid::test_support::grid(&project);
    let mut master = crate::grid::test_support::master(&project.main, &project.scenes);
    let state = super::GridState::default();
    let main_state = super::MasterState::default();
    // The slots and their names, what playback draws over them, and Main's two layers.
    let redraws = |grid: &Grid<'_>, master: &crate::grid::Master<'_>| {
        let overlay = Some(OverlayKey::new(grid));
        let playback = state.overlay_key.replace(overlay) != Some(OverlayKey::new(grid));
        let main = main_state.invalidate(master, draw::SceneBar::of(master));
        [state.invalidate_base(grid), playback, main.0, main.1]
    };
    assert_eq!(redraws(&grid, &master), [true; 4], "the first frame draws");
    assert_eq!(redraws(&grid, &master), [false; 4]);
    let swapped = crate::control::Theme::sentinel(0);
    grid.theme = swapped;
    master.theme = swapped;
    assert_eq!(redraws(&grid, &master), [true; 4]);
    assert_eq!(redraws(&grid, &master), [false; 4]);
}
