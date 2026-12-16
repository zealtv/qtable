//! The clip editor's lane-name column width: the one place the Events and Overview editor reads
//! how wide its names draw.
//!
//! Live has no lane-name column to copy (a Live 12 check on 2026-12-16 found none in Clip View),
//! so this is qtable's own (decided 2026-12-16): one width for the whole set, saved with it,
//! dragged from the column's right edge in the clip editor. The timeline keeps its right edge and
//! scales, so every clip's timeline starts at the same x. A double-click on the edge fits the
//! longest name of the clip showing.
use crate::app::App;
use qtable_engine::{edit::ProjectEdit, engine::Command, model::Project};

/// The width the column draws until it is dragged, and the one a stored `None` means.
pub(crate) const DEFAULT: f32 = super::event_timeline_math::LABEL_WIDTH;
/// The narrowest column: an event name's first few letters, or a message's `…/last` segment.
pub(crate) const MIN: f32 = 64.0;
/// What the timeline keeps of the editor's width: the column is at most the editor's width less
/// this, but never held below the default, so a narrow editor draws a set at the default as
/// before.
pub(crate) const TIMELINE_KEEPS: f32 = 240.0;
/// The widest a double-click's fit makes the column, however long the clip's names.
pub(crate) const FIT_MAX: f32 = 360.0;

/// The widest the column draws in an editor canvas `canvas` px wide.
fn max(canvas: f32) -> f32 {
    (canvas - TIMELINE_KEEPS).max(DEFAULT)
}

/// The column's width in an editor `canvas` px wide, from the set's width (`None`: the default),
/// held to the range.
pub(crate) fn shown(width: Option<f32>, canvas: f32) -> f32 {
    width.unwrap_or(DEFAULT).round().clamp(MIN, max(canvas))
}

/// What the set stores for `width`: nothing at the default, so a later change to the default
/// moves every set left alone.
pub(crate) fn stored(width: f32) -> Option<u16> {
    let width = width.round().clamp(0.0, f32::from(u16::MAX));
    (width != DEFAULT).then_some(width as u16)
}

/// The width the column draws now: a drag's preview while the edge is held, else the set's.
pub(crate) fn current(project: &Project, drag: Option<f32>) -> Option<f32> {
    drag.or(project.lane_label_width.map(f32::from))
}

/// A drag's preview: both editor canvases draw it until the release stores it.
pub(crate) fn preview(app: &mut App, width: f32) {
    app.clip_view.editor.label_drag = Some(width);
}

/// The release of a drag, or a double-click's fit: the set takes `width`. A width the set
/// already holds makes no edit, so a click on the edge leaves the set unchanged.
pub(crate) fn commit(app: &mut App, width: f32) {
    app.clip_view.editor.label_drag = None;
    let width = stored(width);
    if app.project().lane_label_width != width {
        crate::edit_actions::execute_edit(
            app,
            Command::Edit(ProjectEdit::SetLaneLabelWidth { width }),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_range_runs_from_64_to_the_editor_less_240_never_below_the_default() {
        assert_eq!(shown(None, 800.0), DEFAULT);
        assert_eq!(shown(Some(10.0), 800.0), MIN);
        assert_eq!(shown(Some(500.0), 800.0), 500.0);
        assert_eq!(shown(Some(700.0), 800.0), 560.0);
        // A narrow editor still draws the default, and a stored width up to it.
        assert_eq!(shown(None, 300.0), DEFAULT);
        assert_eq!(shown(Some(300.0), 300.0), DEFAULT);
        assert_eq!(shown(Some(100.0), 300.0), 100.0);
        assert_eq!(shown(Some(200.4), 800.0), 200.0);
    }

    #[test]
    fn the_default_stores_nothing() {
        assert_eq!(stored(DEFAULT), None);
        assert_eq!(stored(148.3), None);
        assert_eq!(stored(64.0), Some(64));
        assert_eq!(stored(300.6), Some(301));
    }
}
