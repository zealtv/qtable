//! A grid over a project with no playback, for tests of hit testing, hover help and clicks.
use super::{Cell, CellStatus, Grid, LayoutCache, Master};
use qtable_engine::model::{Project, Scene, Track};

pub(super) fn grid(project: &Project) -> Grid<'_> {
    let marks = super::script_mark::Marks::default();
    Grid {
        theme: crate::control::LIVE_DARK,
        drag: Default::default(),
        pointer: Default::default(),
        drag_viewport: Default::default(),
        rows_viewport: Default::default(),
        drag_h: 400.,
        shown: Default::default(),
        status_row: false,
        tracks: &project.tracks,
        scenes: &project.scenes,
        cells: project
            .tracks
            .iter()
            .map(|t| {
                t.slots
                    .iter()
                    .map(|s| Cell {
                        clip: s.clip.as_ref(),
                        script: s.clip.as_ref().and_then(|clip| marks.of(clip)),
                        stop_button: s.has_stop_button,
                        status: CellStatus::Stopped,
                        follow_queued: false,
                        selected: false,
                        ghost: false,
                    })
                    .collect()
            })
            .collect(),
        scene_stop: Vec::new(),
        pending_stop: vec![None; project.tracks.len()],
        blink_on: false,
        selected_tracks: &[],
        moved: Default::default(),
        revision: 0,
        layout: LayoutCache::default().get(project, 0),
        shift_down: false,
        selected: None,
        selected_clips: Vec::new(),
        selected_scene: None,
        owner: None,
        cell: None,
        focused: None,
        select_on_launch: true,
    }
}

pub(super) fn master<'a>(main: &'a Track, scenes: &'a [Scene]) -> Master<'a> {
    Master {
        theme: crate::control::LIVE_DARK,
        width: crate::grid::MASTER_W,
        pointer: Default::default(),
        header_h: crate::grid::HEADER_H,
        shown: Default::default(),
        status_row: false,
        main,
        clip: None,
        scenes,
        selected_scene: None,
        selected_scenes: &[],
        owner: None,
        cell: None,
        last_triggered_scene: None,
        queued_follow_scene: None,
        scene_follow: None,
        follow_enabled: true,
        blink_on: false,
        moved: Default::default(),
        revision: 0,
        focused: None,
        select_on_launch: true,
    }
}
