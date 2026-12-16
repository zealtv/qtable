//! Clip slots selected across tracks and scenes, through the canvas's own presses: a click, then
//! Shift-click for the rectangle from the anchor and Command-click to add or remove one slot,
//! empty slots included, as Live 12 selected them on 2026-12-16. The tracks here differ in width,
//! so every press lands where the real layout puts the slot.
use super::cache::GridState;
use super::*;
use crate::app::App;
use crate::messages::{EditMessage, Message};
use iced::keyboard::{self, Key, Modifiers};
use qtable_engine::edit::ProjectEdit;
use qtable_engine::engine::{Command, Engine};
use qtable_engine::model::{BeatTime, ClipId, LIVE_CLIP_PALETTE, Project, Scene};

pub(super) const NARROW: TrackId = TrackId(1);
pub(super) const PLAIN: TrackId = TrackId(2);
pub(super) const MEMBER: TrackId = TrackId(3);
pub(super) const WIDE: TrackId = TrackId(4);
pub(super) const GROUP: TrackId = TrackId(107);
pub(super) const ROWS: usize = 5;

/// Four clip tracks 64, 104, 208 and 292 points wide, the third inside group 107, over five
/// scenes. Each holds one clip on the diagonal (rows 0 to 3); every other slot is empty.
pub(super) fn project(folded: bool) -> Project {
    let tracks: Vec<_> = [(NARROW, 64), (PLAIN, 104), (MEMBER, 208), (WIDE, 292)]
        .into_iter()
        .enumerate()
        .map(|(row, (id, width))| {
            let mut track = Track::new(id, format!("T{}", id.0), ROWS);
            track.width = Some(width);
            let clip = Clip::new(
                ClipId(id.0 + 10),
                format!("C{}", id.0),
                BeatTime(960),
                LIVE_CLIP_PALETTE[row],
            );
            track.slots[row].clip = Some(clip.unwrap());
            track
        })
        .collect();
    let mut project = Project {
        tracks,
        scenes: (1..=ROWS as u64)
            .map(|id| Scene {
                id: SceneId(id),
                name: String::new(),
                follow_actions: Default::default(),
                tempo: None,
                time_signature: None,
            })
            .collect(),
        ..Project::default()
    };
    let mut group = Track::new_group(GROUP, "G", ROWS);
    group.fold_state = folded;
    project.insert_group(group, &[MEMBER]);
    project
}

pub(super) fn app(folded: bool) -> App {
    App::new(Engine::new(project(folded)).unwrap(), "120".into(), None)
}

pub(super) fn sel(track: TrackId, slot: usize) -> Selection {
    Selection { track, slot }
}

/// Every slot of the rectangle over `tracks` and `rows`, in track then slot order.
pub(super) fn block(tracks: &[TrackId], rows: std::ops::RangeInclusive<usize>) -> Vec<Selection> {
    tracks
        .iter()
        .flat_map(|&t| rows.clone().map(move |s| sel(t, s)))
        .collect()
}

pub(super) fn selected(app: &App) -> Vec<Selection> {
    app.selection.selected_clips(app.project())
}

/// The grid as the window draws it for `app`'s selection.
pub(super) fn grid(app: &App) -> Grid<'_> {
    let mut grid = test_support::grid(app.project());
    grid.selected = app.selection.clip;
    grid.selected_clips = selected(app);
    grid
}

/// A point in the name area of `track`'s slot on `row`, wherever the layout puts that column.
pub(super) fn at(grid: &Grid<'_>, track: TrackId, row: usize) -> Point {
    let (ci, col) = grid
        .layout
        .columns
        .iter()
        .enumerate()
        .find(|(_, c)| c.index.is_some_and(|i| grid.tracks[i].id == track) && c.track().is_some())
        .expect("the track has a visible column");
    Point::new(
        grid.layout.xs[ci] + col.width - 6.0,
        grid.layout.header_h + row as f32 * (CELL_H + GAP) + CELL_H / 2.0,
    )
}

pub(super) fn event(
    grid: &Grid<'_>,
    state: &mut GridState,
    e: canvas::Event,
    at: Point,
) -> Option<Action> {
    grid.update(
        state,
        &e,
        Rectangle::new(Point::ORIGIN, iced::Size::new(1200.0, 400.0)),
        mouse::Cursor::Available(at),
    )
    .and_then(|a| a.into_inner().0)
}

/// What a press (and, if the press published nothing, its release) with `held` publishes.
pub(super) fn press(app: &App, track: TrackId, row: usize, held: Modifiers) -> Option<Action> {
    let grid = grid(app);
    let mut state = GridState::default();
    let point = at(&grid, track, row);
    event(
        &grid,
        &mut state,
        canvas::Event::Keyboard(keyboard::Event::ModifiersChanged(held)),
        Point::ORIGIN,
    );
    let pressed = event(
        &grid,
        &mut state,
        canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
        point,
    );
    pressed.or_else(|| {
        event(
            &grid,
            &mut state,
            canvas::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
            point,
        )
    })
}

pub(super) fn click(app: &mut App, track: TrackId, row: usize, held: Modifiers) {
    let action = press(app, track, row, held).expect("a click selects");
    let _ = crate::update::update(app, Message::Grid(action));
}

fn colours(app: &App) -> Vec<qtable_engine::model::Colour> {
    [NARROW, PLAIN, MEMBER, WIDE]
        .iter()
        .enumerate()
        .map(|(row, &t)| app.project().clip(t, row).unwrap().colour)
        .collect()
}

#[test]
fn shift_click_selects_the_rectangle_across_tracks_of_mixed_width_empty_slots_included() {
    let mut app = app(false);
    click(&mut app, NARROW, 0, Modifiers::NONE);
    assert_eq!(
        press(&app, WIDE, 3, Modifiers::SHIFT),
        Some(Action::ClickClip {
            track: WIDE,
            slot: 3,
            range: true,
        }),
        "a Shift press selects and drags nothing"
    );
    click(&mut app, WIDE, 3, Modifiers::SHIFT);
    // Sixteen slots, four of them clips; the group's own column takes none.
    assert_eq!(selected(&app), block(&[NARROW, PLAIN, MEMBER, WIDE], 0..=3));
    // The Detail View and the highlighted scene follow the slot clicked last.
    assert_eq!(app.selection.clip, Some(sel(WIDE, 3)));
    assert_eq!(
        scene_area::selected_row(
            app.selection.clip,
            app.selection.scene,
            app.selection.cell,
            &app.project().scenes
        ),
        Some(3)
    );
    // A second Shift-click re-forms the rectangle from the same anchor, shrinking it.
    click(&mut app, PLAIN, 1, Modifiers::SHIFT);
    assert_eq!(selected(&app), block(&[NARROW, PLAIN], 0..=1));
    // Upwards and leftwards from an empty anchor too.
    click(&mut app, MEMBER, 4, Modifiers::NONE);
    click(&mut app, PLAIN, 3, Modifiers::SHIFT);
    assert_eq!(selected(&app), block(&[PLAIN, MEMBER], 3..=4));
    // A plain click selects one slot again.
    click(&mut app, WIDE, 4, Modifiers::NONE);
    assert_eq!(selected(&app), [sel(WIDE, 4)]);
}

#[test]
fn command_click_adds_or_removes_one_slot_in_any_track_and_shift_keeps_it() {
    let mut app = app(false);
    click(&mut app, NARROW, 0, Modifiers::NONE);
    // An empty slot in another track joins.
    click(&mut app, WIDE, 4, Modifiers::COMMAND);
    assert_eq!(selected(&app), [sel(NARROW, 0), sel(WIDE, 4)]);
    assert_eq!(app.selection.clip, Some(sel(WIDE, 4)));
    // Shift then runs from the slot Command-clicked, and keeps the slot picked before it.
    click(&mut app, MEMBER, 3, Modifiers::SHIFT);
    let mut want = vec![sel(NARROW, 0)];
    want.extend(block(&[MEMBER, WIDE], 3..=4));
    assert_eq!(selected(&app), want);
    // Command again takes a slot out; the Detail View moves to one still selected.
    click(&mut app, MEMBER, 3, Modifiers::COMMAND);
    want.retain(|s| *s != sel(MEMBER, 3));
    assert_eq!(selected(&app), want);
    assert!(want.contains(&app.selection.clip.unwrap()));
    // Taking out the last one leaves nothing selected.
    click(&mut app, NARROW, 2, Modifiers::NONE);
    click(&mut app, NARROW, 2, Modifiers::COMMAND);
    assert_eq!(app.selection.clip, None);
    assert!(selected(&app).is_empty());
}

#[test]
fn a_rectangle_across_a_folded_group_takes_nothing_from_its_hidden_tracks() {
    let mut app = app(true);
    click(&mut app, PLAIN, 0, Modifiers::NONE);
    click(&mut app, WIDE, 3, Modifiers::SHIFT);
    assert_eq!(selected(&app), block(&[PLAIN, WIDE], 0..=3));
}

#[test]
fn colour_and_the_activator_reach_every_selected_clip_across_tracks_in_one_undo_step() {
    let mut app = app(false);
    let before = colours(&app);
    click(&mut app, NARROW, 0, Modifiers::NONE);
    click(&mut app, WIDE, 4, Modifiers::SHIFT);
    // A right-click on a selected empty slot keeps the whole selection.
    let grid = grid(&app);
    let right = event(
        &grid,
        &mut GridState::default(),
        canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)),
        at(&grid, PLAIN, 4),
    )
    .expect("a right-click opens the slot menu");
    drop(grid);
    let _ = crate::update::update(&mut app, Message::Grid(right));
    assert_eq!(selected(&app).len(), 20);
    let _ = crate::update::update(&mut app, Message::ReleaseKeys);
    let colour = LIVE_CLIP_PALETTE[20];
    let revision = app.project_revision();
    let _ = crate::update::update(
        &mut app,
        Message::Edit(EditMessage::RecolourSelected(colour)),
    );
    assert_eq!(colours(&app), [colour; 4]);
    assert_eq!(app.project_revision(), revision + 1, "one edit");
    let _ = crate::undo::update(&mut app, crate::undo::Step::Undo);
    assert_eq!(colours(&app), before);
    // `0` turns all four off, as one step, with the selection made again after the undo.
    click(&mut app, NARROW, 0, Modifiers::NONE);
    click(&mut app, WIDE, 3, Modifiers::SHIFT);
    app.focus = crate::focus::Focus::Grid;
    let revision = app.project_revision();
    let zero =
        crate::focus::event_message(&Key::Character("0".into()), Modifiers::NONE, false, true)
            .unwrap();
    let _ = crate::update::update(&mut app, zero);
    let active: Vec<_> = [NARROW, PLAIN, MEMBER, WIDE]
        .iter()
        .enumerate()
        .map(|(row, &t)| app.project().clip(t, row).unwrap().active)
        .collect();
    assert_eq!(active, [false; 4]);
    assert_eq!(app.project_revision(), revision + 1, "one edit");
}

#[test]
fn command_a_selects_every_visible_slot() {
    let mut app = app(true);
    click(&mut app, PLAIN, 2, Modifiers::NONE);
    app.focus = crate::focus::Focus::Grid;
    let all =
        crate::focus::event_message(&Key::Character("a".into()), Modifiers::COMMAND, false, true)
            .unwrap();
    let _ = crate::update::update(&mut app, all);
    // The folded group's member is hidden, so its slots stay out.
    assert_eq!(selected(&app), block(&[NARROW, PLAIN, WIDE], 0..=4));
    assert_eq!(
        app.selection.clip,
        Some(sel(PLAIN, 2)),
        "the Detail View stays"
    );
    // Shift-click then re-forms the rectangle from the top-left slot.
    click(&mut app, PLAIN, 1, Modifiers::SHIFT);
    assert_eq!(selected(&app), block(&[NARROW, PLAIN], 0..=1));
}

#[test]
fn the_selection_keeps_its_slots_when_scenes_and_tracks_move_under_it() {
    let mut app = app(false);
    click(&mut app, NARROW, 1, Modifiers::NONE);
    click(&mut app, PLAIN, 2, Modifiers::SHIFT);
    // A scene added at the top, as a controller or another client might: every slot moves down.
    let add = ProjectEdit::AddScene {
        at: 0,
        name: "New".into(),
    };
    assert!(crate::edit_actions::run_edit(&mut app, Command::Edit(add)));
    assert_eq!(selected(&app), block(&[NARROW, PLAIN], 2..=3));
    assert_eq!(app.selection.clip, Some(sel(PLAIN, 3)));
    // Reordered tracks keep their slots.
    let place = ProjectEdit::PlaceTrack {
        track: PLAIN,
        before: Some(NARROW),
        group: None,
    };
    assert!(crate::edit_actions::run_edit(
        &mut app,
        Command::Edit(place)
    ));
    assert_eq!(app.project().tracks[0].id, PLAIN);
    assert_eq!(selected(&app), block(&[PLAIN, NARROW], 2..=3));
    // A removed scene drops its slots and leaves the others named.
    let gone = app.project().scenes[2].id;
    let remove = ProjectEdit::RemoveScenes { scenes: vec![gone] };
    assert!(crate::edit_actions::run_edit(
        &mut app,
        Command::Edit(remove)
    ));
    assert_eq!(selected(&app), block(&[PLAIN, NARROW], 2..=2));
    // An undo, here of all three edits (one gesture), leaves the slot clicked last, in its scene.
    let _ = crate::undo::update(&mut app, crate::undo::Step::Undo);
    assert_eq!(app.project().scenes.len(), ROWS);
    assert_eq!(selected(&app), [sel(PLAIN, 2)]);
}

#[test]
fn a_selection_across_tracks_does_not_drag_yet() {
    let mut app = app(false);
    click(&mut app, NARROW, 0, Modifiers::NONE);
    click(&mut app, PLAIN, 2, Modifiers::SHIFT);
    let grid = grid(&app);
    let mut state = GridState::default();
    // The press is on the clip in the selection's second track.
    let from = at(&grid, PLAIN, 1);
    let to = at(&grid, PLAIN, 4);
    let left = mouse::Button::Left;
    assert_eq!(
        event(
            &grid,
            &mut state,
            canvas::Event::Mouse(mouse::Event::ButtonPressed(left)),
            from
        ),
        None,
        "a press on a member waits"
    );
    event(
        &grid,
        &mut state,
        canvas::Event::Mouse(mouse::Event::CursorMoved { position: to }),
        to,
    );
    let released = event(
        &grid,
        &mut state,
        canvas::Event::Mouse(mouse::Event::ButtonReleased(left)),
        to,
    );
    assert!(
        !matches!(
            released,
            Some(Action::DropClip { .. } | Action::DropClips { .. })
        ),
        "{released:?}"
    );
}
