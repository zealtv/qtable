//! A narrow track drops whole elements in the ladder's order, through the whole window's real
//! layout: the strip controls a column shows at 24, 64 and 104 points, where they sit, and the
//! title and clip names its canvas draws.
use super::*;
use crate::app::App;
use crate::control_focus::{ControlOwner, View};
use crate::drafts::{ControlId, DraftKey, TrackField};
use iced::{Rectangle, Size};
use qtable_engine::engine::Engine;
use qtable_engine::model::{Clip, ClipId, Track, TrackId};

const WINDOW: Size = Size::new(1400.0, 1000.0);

/// Three tracks, 24, 64 and 104 points wide (the last at the default), each with a clip.
fn app() -> App {
    let mut project = crate::files::new_project();
    project.tracks.push(Track::new(TrackId(2), "Kick", 8));
    project.tracks.push(Track::new(TrackId(3), "Snare", 8));
    project.tracks[0].width = Some(24);
    project.tracks[1].width = Some(64);
    for (index, track) in project.tracks.iter_mut().enumerate() {
        track.slots[0].clip = Some(
            Clip::new(
                ClipId(10 + index as u64),
                "Intro",
                qtable_engine::model::BeatTime(3840),
                qtable_engine::model::LIVE_CLIP_PALETTE[0],
            )
            .unwrap(),
        );
    }
    App::new(Engine::new(project).unwrap(), "120".into(), None)
}

/// Every control the window shows, with where it sits.
fn shown(app: &App) -> Vec<(ControlId, Rectangle)> {
    let mut view = crate::view::view(app);
    crate::control_focus::test_registry::rectangles_in(&mut view, WINDOW)
}

fn find(shown: &[(ControlId, Rectangle)], id: ControlId) -> Option<Rectangle> {
    shown.iter().find(|(seen, _)| *seen == id).map(|(_, r)| *r)
}

/// One column's strip controls. The meter and the ms switch take no focus, so they are read
/// through their neighbours: the switches sit under the meter, and the delay field takes the
/// ms switch's room when it goes.
struct Strip {
    route: Option<Rectangle>,
    path: Option<Rectangle>,
    delay: Option<Rectangle>,
    activator: Rectangle,
    solo: Rectangle,
}

fn strip(shown: &[(ControlId, Rectangle)], track: TrackId) -> Strip {
    let action = |name| ControlId::action(View::Mixer, name, ControlOwner::Track(track));
    let field = |field| ControlId::field(View::Mixer, DraftKey::Track(track, field));
    Strip {
        route: find(shown, action("route")),
        path: find(shown, field(TrackField::Path)),
        delay: find(shown, field(TrackField::Delay)),
        activator: find(shown, action("activator")).expect("the Activator never leaves"),
        solo: find(shown, action("solo")).expect("Solo never leaves"),
    }
}

#[test]
fn a_narrow_track_keeps_its_switches_and_drops_the_rest_whole() {
    let app = app();
    let shown = shown(&app);
    let ids: Vec<TrackId> = app.project().tracks.iter().map(|t| t.id).collect();
    let columns = layout::columns(app.project(), qtable_engine::model::Region::Tracks);
    let inset = crate::style::detail::STRIP_INSET;
    let inside = |index: usize| columns[index].width - 2.0 * inset;
    let (narrow, middle, default) = (
        strip(&shown, ids[0]),
        strip(&shown, ids[1]),
        strip(&shown, ids[2]),
    );

    // 104, the default: everything, at the sizes the Mixer always had, the ms switch beside
    // the delay field.
    assert!(default.route.is_some() && default.path.is_some());
    assert_eq!(default.activator.width, 46.0);
    assert_eq!(default.activator.y, default.solo.y);
    assert!(
        default.delay.unwrap().width < inside(2),
        "the ms switch shows"
    );

    // 64: everything but the ms switch, the field taking its room; the switches halve the
    // narrower column, side by side under a meter of the default's height.
    assert!(middle.route.is_some() && middle.path.is_some());
    assert_eq!(
        middle.delay.unwrap().width,
        inside(1),
        "the ms switch is the first to go"
    );
    assert_eq!(middle.activator.y, middle.solo.y, "side by side");
    assert_eq!(middle.activator.width, (inside(1) - 4.0) / 2.0);
    assert_eq!(middle.activator.y, default.activator.y);

    // 24: only the meter and the two switches, stacked, each as wide as the column's inside;
    // the meter gives the second switch its row.
    assert!(
        narrow.route.is_none() && narrow.path.is_none(),
        "routing goes whole"
    );
    assert!(narrow.delay.is_none(), "Track Delay goes whole");
    assert_eq!((narrow.activator.width, narrow.solo.width), (16.0, 16.0));
    assert_eq!(
        narrow.activator.x, narrow.solo.x,
        "Solo stacks under the Activator"
    );
    assert_eq!(narrow.solo.y, narrow.activator.y + 20.0 + 4.0);
    assert_eq!(
        narrow.solo.y, default.solo.y,
        "the stack ends where the row did"
    );

    // Nothing a column shows reaches past its edges.
    for (index, s) in [narrow, middle, default].into_iter().enumerate() {
        let left = s.activator.x - inset;
        for rect in [Some(s.activator), Some(s.solo), s.route, s.path, s.delay]
            .into_iter()
            .flatten()
        {
            assert!(
                rect.x >= left - 0.01 && rect.x + rect.width <= left + inside(index) + inset + 0.01,
                "track {index}: {rect:?}"
            );
        }
    }
}

#[test]
fn a_narrow_title_shows_the_names_first_letter() {
    // The title each header draws, from the real layout's columns and the grid's own look.
    let app = app();
    let project = app.project();
    let grid = test_support::grid(project);
    let titles: Vec<String> = grid
        .layout
        .columns
        .iter()
        .map(|col| {
            let track = &project.tracks[col.index.unwrap()];
            header::look(
                &crate::control::LIVE_DARK,
                col,
                &header::HeaderFacts::track(track),
                &grid.selection_view(),
            )
            .title
        })
        .collect();
    // 24: the name's first letter, no number; 64 and 104: the whole title.
    assert_eq!(titles, ["T", "2 Kick", "3 Snare"]);
}

#[test]
fn the_strip_cells_follow_the_ladder_for_every_row() {
    // The Output, Path and Track Delay rows draw nothing where their element has gone, and the
    // Mixer always draws: one rule for the cells and the builders (`Fit::shows_row`).
    let mut seen = Vec::new();
    for width in [24.0, 40.0, 44.0, 52.0, 64.0, 104.0] {
        let fit = narrow::Fit::at(width);
        seen.push(
            [
                Row::Output,
                Row::Path,
                Row::Mixer,
                Row::TrackDelay,
                Row::Throughput,
            ]
            .map(|row| fit.shows_row(row)),
        );
    }
    assert_eq!(
        seen,
        [
            [false, false, true, false, false],
            [false, false, true, false, true],
            [false, false, true, true, true],
            [false, true, true, true, true],
            [true, true, true, true, true],
            [true, true, true, true, true],
        ]
    );
}
