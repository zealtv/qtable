//! Clip commands on the selected slot: cut, copy, paste, duplicate, delete and rename, and the
//! message typed into an empty slot (`/`, decided 2026-12-13), which shares the cell's field.
//! Delete, Cut, Copy and Duplicate reach every selected clip when the selection holds the selected slot,
//! and Paste lands at the selection's top-left (decided 2026-12-16). The clipboard
//! belongs to this GUI session, not the project or the OS.
use crate::app::App;
use crate::edit_actions::{execute_edit, execute_structural_edit, run_edit, run_edit_report};
use crate::grid;
use crate::messages::{EditMessage, Message};
use iced::{Element, Length};
use qtable_engine::edit::{EditReport, PastedClip, ProjectEdit};
use qtable_engine::engine::Command;
use qtable_engine::model::{Clip, Track, TrackId};
use std::rc::Rc;

/// What the grid's one clipboard holds, as Live's single clipboard does: a copy of tracks
/// replaces a copied clip and the reverse.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum GridClipboard {
    /// A copied or cut clip, kept whole so paste reproduces it, with the definitions it plays
    /// so a paste onto another track adopts them.
    Clip {
        clip: Clip,
        carried: Vec<qtable_engine::edit::Carried>,
    },
    /// Copied columns of one family, in project order: a group track precedes its members,
    /// with the definitions their Surfaces use, so each pasted Surface gets its own copy.
    Tracks {
        generation: u64,
        tracks: Vec<Track>,
        definitions: qtable_engine::model::Definitions,
    },
    /// Copied devices of one chain, with the definitions their Surfaces use.
    Devices {
        devices: Vec<qtable_engine::model::Device>,
        definitions: qtable_engine::model::Definitions,
    },
    /// Clips copied or cut from a selection of several slots, as a block that keeps its layout
    /// (decided 2026-12-16). The block is the bounding box of the selected slots the grid
    /// showed, empty ones included, `columns` visible clip tracks wide and `rows` scenes tall;
    /// each clip keeps its place in it. The empty slots carry nothing: Live 12 pasted them as
    /// see-through on 2026-12-16. One selected slot copies as `Clip`.
    Block {
        columns: usize,
        rows: usize,
        clips: Vec<BlockClip>,
    },
}

/// One clip of a copied block, `column` visible clip tracks right of and `row` scenes below the
/// block's top-left, with the definitions it plays, as `GridClipboard::Clip` keeps them.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct BlockClip {
    pub column: usize,
    pub row: usize,
    pub clip: Clip,
    pub carried: Vec<qtable_engine::edit::Carried>,
}

/// What the cell's in-place field is typing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum CellField {
    /// A clip's name (⌘R).
    #[default]
    Name,
    /// A message for an empty slot (`/`): Return makes a clip that sends it.
    Message,
}

/// GUI state for clip commands.
#[derive(Default)]
pub(crate) struct ClipActions {
    pub clipboard: Option<GridClipboard>,
    /// The slot whose cell field is open, if any: a clip being renamed, or an empty slot being
    /// typed into.
    pub renaming: Option<grid::Selection>,
    /// The text in the cell field while `renaming` is set.
    pub draft: String,
    /// What the cell field types.
    pub field: CellField,
    /// The engine refused the typed message: the field keeps it and shows the invalid outline,
    /// and the status bar alone says why.
    pub refused: bool,
    /// The other selected clips a name typed in the field also goes to, named by track and
    /// scene when ⌘R opened it over a selection of several slots.
    pub together: Vec<crate::selection::SlotKey>,
}

fn selected_clip(app: &App) -> Option<(grid::Selection, GridClipboard)> {
    let sel = app.selection.clip?;
    let (clip, carried) = copied(app, sel)?;
    Some((sel, GridClipboard::Clip { clip, carried }))
}

/// The clip at `at` with the definitions it plays, for the clipboard.
fn copied(app: &App, at: grid::Selection) -> Option<(Clip, Vec<qtable_engine::edit::Carried>)> {
    let track = app.project().track(at.track)?;
    let clip = track.clip(at.slot)?.clone();
    let carried = qtable_engine::edit::Carried::from_clip(&app.project().definitions, track, &clip);
    Some((clip, carried))
}

/// What Delete, Cut and Copy act on: the selected slot alone, or every slot of a selection
/// that holds it, as the rule colour and the Clip Activator follow.
enum Reach {
    One(grid::Selection),
    /// The selected slots the grid shows, each with its column and row there. A member whose
    /// track a folded group now hides is left out: what can't be seen isn't deleted or copied
    /// (decided 2026-12-16).
    Several(Vec<((usize, usize), grid::Selection)>),
    /// A selected group slot's member slots in its scene, folded or not, each placed by its
    /// order among the group's clip tracks, so a copy keeps their layout even when the grid
    /// doesn't show them.
    Group {
        group: TrackId,
        row: usize,
        placed: Vec<((usize, usize), grid::Selection)>,
    },
}

fn reach(app: &App) -> Option<Reach> {
    let project = app.project();
    let Some(corner) = app.selection.clip else {
        let (group, row, slots) = app.selection.group_slots(project)?;
        return Some(Reach::Group {
            group,
            row,
            placed: slots
                .into_iter()
                .enumerate()
                .map(|(column, at)| ((column, row), at))
                .collect(),
        });
    };
    let slots = app.selection.selected_clips(project);
    if slots.len() < 2 {
        return Some(Reach::One(corner));
    }
    let grid = crate::selection::SlotGrid::of(project);
    Some(Reach::Several(
        slots
            .into_iter()
            .filter_map(|at| {
                let key = crate::selection::SlotKey::of(project, at)?;
                Some((grid.place(key)?, at))
            })
            .collect(),
    ))
}

/// The block a selection of several slots copies, or `None` when no selected slot holds a clip
/// (the clipboard then keeps what it held, as Copy on one empty slot does).
fn block(app: &App, placed: &[((usize, usize), grid::Selection)]) -> Option<GridClipboard> {
    let left = placed.iter().map(|((column, _), _)| *column).min()?;
    let top = placed.iter().map(|((_, row), _)| *row).min()?;
    let right = placed.iter().map(|((column, _), _)| *column).max()?;
    let bottom = placed.iter().map(|((_, row), _)| *row).max()?;
    let clips: Vec<_> = placed
        .iter()
        .filter_map(|&((column, row), at)| {
            let (clip, carried) = copied(app, at)?;
            Some(BlockClip {
                column: column - left,
                row: row - top,
                clip,
                carried,
            })
        })
        .collect();
    (!clips.is_empty()).then_some(GridClipboard::Block {
        columns: right - left + 1,
        rows: bottom - top + 1,
        clips,
    })
}

/// Gives the selected clip a colour; with several clips selected, all of them, as one edit
/// (Live 12.1, checked 2026-12-11). Empty slots in the selection are skipped.
pub(crate) fn recolour_selected(app: &mut App, colour: qtable_engine::model::Colour) {
    if let Some(sel) = app.selection.clip.or_else(|| first_group_clip(app)) {
        recolour_clip(app, sel, colour);
    }
}

/// A colour pick on clip `at`: the whole selection when `at` belongs to a multi-clip selection,
/// otherwise `at` alone.
pub(crate) fn recolour_clip(
    app: &mut App,
    at: grid::Selection,
    colour: qtable_engine::model::Colour,
) {
    let selected = app.selection.selected_clips(app.project());
    let wanted = if selected.contains(&at) {
        selected
    } else {
        vec![at]
    };
    let clips: Vec<_> = wanted
        .into_iter()
        .filter(|c| app.project().clip(c.track, c.slot).is_some())
        .map(|c| (c.track, c.slot))
        .collect();
    let edit = match clips.as_slice() {
        [] => return,
        &[(track, slot)] => ProjectEdit::RecolourClip {
            track,
            slot,
            colour,
        },
        _ => ProjectEdit::RecolourClips { clips, colour },
    };
    execute_edit(app, Command::Edit(edit));
}

/// The Clip Activator, from the Clip View's switch or `0` in the grid: turns the clip at `at`
/// off or on, and with it every selected clip when `at` is one of them, as Recolour does. All
/// of them take the opposite of `at`'s state, as one undo step.
pub(crate) fn toggle_active(app: &mut App, at: grid::Selection) {
    let Some(active) = app
        .project()
        .clip(at.track, at.slot)
        .map(|clip| !clip.active)
    else {
        return;
    };
    let selected = app.selection.selected_clips(app.project());
    let wanted = if selected.contains(&at) {
        selected
    } else {
        vec![at]
    };
    let clips: Vec<_> = wanted
        .into_iter()
        .filter(|c| app.project().clip(c.track, c.slot).is_some())
        .map(|c| (c.track, c.slot))
        .collect();
    execute_edit(
        app,
        Command::Edit(ProjectEdit::SetClipsActive { clips, active }),
    );
}

/// `0` on the grid: the Clip Activator of the selected clip and the rest of the selection.
/// With an empty slot selected it does nothing.
pub(crate) fn toggle_selected_active(app: &mut App) {
    if let Some(at) = app.selection.clip.or_else(|| first_group_clip(app)) {
        toggle_active(app, at);
    }
}

/// The first clip a selected group slot reaches, which stands for the selected clip in the
/// commands that take their direction from it.
pub(crate) fn first_group_clip(app: &App) -> Option<grid::Selection> {
    let project = app.project();
    let (_, _, slots) = app.selection.group_slots(project)?;
    slots
        .into_iter()
        .find(|at| project.clip(at.track, at.slot).is_some())
}

/// ⌘E, or the slot menu's Toggle Stop Button: the selected slot's stop button on or off. With
/// several slots selected, every selected empty slot's, all one way, as one undo step: off when
/// any of them has one, otherwise on, as Live 12 did over a mixed selection on 2026-12-20.
/// Clips in the selection are skipped, as Live skipped them, and so is the edit when the
/// selection holds no empty slot. A group's slot stands for its tracks' slots in that scene
/// (Live 12.1.1, 2026-12-30).
pub(crate) fn toggle_selected_stop(app: &mut App) {
    let project = app.project();
    let selected = app.selection.selected_clips(project);
    let alone = app.selection.clip.filter(|_| selected.len() < 2);
    let edit = if let Some(corner) = alone {
        let Some(slot) = project.clip_slot(corner.track, corner.slot) else {
            return;
        };
        ProjectEdit::SetSlotStopButton {
            track: corner.track,
            slot: corner.slot,
            enabled: !slot.has_stop_button,
        }
    } else {
        let empty: Vec<_> = selected
            .into_iter()
            .filter_map(|at| Some((at, project.clip_slot(at.track, at.slot)?)))
            .filter(|(_, slot)| slot.clip.is_none())
            .collect();
        if empty.is_empty() {
            return;
        }
        let any = empty.iter().any(|(_, slot)| slot.has_stop_button);
        ProjectEdit::SetSlotStopButtons {
            slots: empty.iter().map(|(at, _)| (at.track, at.slot)).collect(),
            enabled: !any,
        }
    };
    execute_edit(app, Command::Edit(edit));
}

/// ⌘A on the grid with a slot selected: every slot of the visible clip tracks, empty ones
/// included, as Live's "Select All Clips/Slots" does. The Detail View stays on the slot it
/// showed. With a scene or a track title selected it does nothing.
pub(crate) fn select_all(app: &mut App) {
    if app.selection.clip.is_none() {
        return;
    }
    app.selection
        .clips
        .all(&crate::selection::SlotGrid::of(app.engine.project()));
}

/// True when the clipboard holds a clip, or a block of clips, a slot can take.
pub(crate) fn has_clip_to_paste(app: &App) -> bool {
    matches!(
        app.clip_actions.clipboard,
        Some(GridClipboard::Clip { .. } | GridClipboard::Block { .. })
    )
}

/// Where Paste lands.
struct Landing {
    /// The track each copied column goes to, from the first.
    columns: Vec<TrackId>,
    row: usize,
    /// The group whose slot is pasted on, which stays selected.
    group: Option<TrackId>,
}

/// Paste lands from the top-left of the selection's bounding box over the clip tracks the grid shows
/// (decided 2026-12-16), or from the slot itself when one is selected. On a group's slot it goes into the
/// group from its first track, folded or not (decided 2026-12-30; Live 12.1.1 lost the first clip there),
/// so a copied group's slot puts each clip on its own track. Past the group's last track it goes on over the
/// tracks to the right, as it does from the first track's own slot.
fn landing(app: &App) -> Option<Landing> {
    let project = app.project();
    let grid = crate::selection::SlotGrid::of(project);
    let (left, row) = match reach(app)? {
        Reach::One(at) => grid.place(crate::selection::SlotKey::of(project, at)?)?,
        Reach::Several(placed) => (
            placed.iter().map(|((column, _), _)| *column).min()?,
            placed.iter().map(|((_, row), _)| *row).min()?,
        ),
        Reach::Group { group, row, placed } => {
            let mut columns: Vec<_> = placed.iter().map(|(_, at)| at.track).collect();
            let place = |id: TrackId| project.tracks.iter().position(|track| track.id == id);
            let last = place(*columns.last()?);
            let right = grid.from(0).iter().filter(|id| place(**id) > last);
            columns.extend(right);
            return Some(Landing {
                columns,
                row,
                group: Some(group),
            });
        }
    };
    Some(Landing {
        columns: grid.from(left).to_vec(),
        row,
        group: None,
    })
}

/// One availability rule for the grid shortcut and slot menu.
pub(crate) fn can_paste(app: &App) -> bool {
    crate::device_chain::can_paste_grid(app)
        || crate::track_clipboard::holds_tracks(app)
        || (has_clip_to_paste(app) && !app.selection.selected_clips(app.project()).is_empty())
}

/// A selected slot wins over its track: ⌘C copies the clip there, or the selection's clips as a
/// block, else the selected columns.
pub(crate) fn copy(app: &mut App) {
    let copied = match reach(app) {
        None => {
            crate::track_clipboard::copy(app);
            return;
        }
        Some(Reach::One(_)) => selected_clip(app).map(|(_, clip)| clip),
        Some(Reach::Several(placed) | Reach::Group { placed, .. }) => block(app, &placed),
    };
    if let Some(copied) = copied {
        app.clip_actions.clipboard = Some(copied);
    }
}

/// Cut keeps the clipboard only if the slots really clear, the whole selection in one undo step.
pub(crate) fn cut(app: &mut App) {
    let (copied, deleted) = match reach(app) {
        None => return,
        Some(Reach::One(sel)) => match selected_clip(app) {
            Some((_, clip)) => (clip, delete_slot(app, sel)),
            None => return,
        },
        Some(Reach::Several(placed) | Reach::Group { placed, .. }) => match block(app, &placed) {
            Some(copied) => (copied, delete_slots(app, &placed, true)),
            None => return,
        },
    };
    if deleted {
        app.clip_actions.clipboard = Some(copied);
    }
}

pub(crate) fn paste(app: &mut App) {
    if !can_paste(app) {
        return;
    }
    match app.clip_actions.clipboard.clone() {
        Some(GridClipboard::Clip { clip, carried }) => paste_clip(app, clip, carried),
        Some(GridClipboard::Block { clips, .. }) => paste_block(app, clips),
        Some(GridClipboard::Tracks {
            generation,
            tracks,
            definitions,
        }) if generation == app.project_generation => {
            crate::track_clipboard::paste(app, tracks, definitions)
        }
        Some(GridClipboard::Devices { .. }) => {
            crate::device_chain::paste(app, false);
        }
        Some(GridClipboard::Tracks { .. }) | None => {}
    }
}

/// One copied clip: into the selected slot, or with several slots selected, once at their
/// top-left, which is then selected alone (decided 2026-12-16). On a group's slot, into its first track.
fn paste_clip(app: &mut App, clip: Clip, carried: Vec<qtable_engine::edit::Carried>) {
    let several = matches!(reach(app), Some(Reach::Several(_)));
    let at = match app.selection.clip.filter(|_| !several) {
        Some(at) => at,
        None => {
            let landing = landing(app);
            let first = landing.and_then(|to| Some((*to.columns.first()?, to.row)));
            let Some((track, slot)) = first else {
                return;
            };
            grid::Selection { track, slot }
        }
    };
    let pasted = execute_structural_edit(
        app,
        Command::Edit(ProjectEdit::PasteClip {
            track: at.track,
            slot: at.slot,
            clip: Box::new(clip),
            carried,
        }),
    );
    if pasted && several {
        crate::update::grid_actions::update(app, grid::Action::Select(at.track, at.slot));
    }
}

/// A copied block: its top-left where `landing` says, each column on the next clip track to the
/// right and each row on the next scene down, as Live 12 pasted on 2026-12-16. Its clips replace what they land on and its empty slots leave what is under them
/// (decided 2026-12-16); scenes are added for rows past the last; a block wider than the
/// clip tracks from there to the right is refused, with nothing changed. Each clip that
/// crosses tracks brings what it plays. One undo step; the pasted clips are selected, or the group's slot
/// they went in by.
fn paste_block(app: &mut App, clips: Vec<BlockClip>) {
    let Some(Landing {
        columns,
        row: top,
        group,
    }) = landing(app)
    else {
        app.status
            .show_error("Paste Clips: select a slot on a clip track");
        return;
    };
    // The block's empty columns and rows past its last clip land nothing, so only its clips
    // decide how far it reaches.
    let wide = clips.iter().map(|c| c.column + 1).max().unwrap_or(0);
    let room = columns.len();
    if wide > room {
        app.status.show_error(format!(
            "Paste Clips: the clips span {wide} tracks, and {room} {} from {} to the right",
            if room == 1 {
                "clip track stands"
            } else {
                "clip tracks stand"
            },
            if group.is_some() {
                "the group's first"
            } else {
                "this one"
            }
        ));
        return;
    }
    let project = app.project();
    let pasted: Vec<_> = clips
        .into_iter()
        .filter_map(|c| {
            Some(PastedClip {
                track: *columns.get(c.column)?,
                slot: top + c.row,
                clip: c.clip,
                carried: c.carried,
            })
        })
        .collect();
    let replaced = pasted
        .iter()
        .filter(|c| project.clip(c.track, c.slot).is_some())
        .count();
    let scenes = project.scenes.len();
    let landed: Vec<_> = pasted
        .iter()
        .map(|c| grid::Selection {
            track: c.track,
            slot: c.slot,
        })
        .collect();
    let corner = app.selection.clip;
    cancel_rename(app);
    let Some(report) = run_edit_report(
        app,
        Command::Edit(ProjectEdit::PasteClips { clips: pasted }),
        None,
    ) else {
        return;
    };
    app.drafts.clear_inspector();
    match group {
        // It reaches what landed in the group, folded or not.
        Some(group) => crate::update::grid_actions::update(
            app,
            grid::Action::SelectColumn(crate::selection::ColumnOwner::Group(group), Some(top)),
        ),
        None => {
            let grid = crate::selection::SlotGrid::of(app.project());
            let left = grid.from(0).iter().position(|id| *id == columns[0]);
            select_pasted(app, &landed, corner, (left.unwrap_or(0), top));
        }
    }
    let added = app.project().scenes.len().saturating_sub(scenes);
    let line = block_line("Pasted", landed.len(), replaced, added, &report);
    app.status.show(line, crate::status::Severity::Notice);
}

/// The status line of an edit that lands a block of clips (paste, Duplicate, a block drag):
/// "Pasted 3 clips, replaced 1, added 2 scenes", then what the edit converted or left reading
/// nothing ("; 1 message now refers…"). Each caller counts what it replaced by its own rule.
pub(crate) fn block_line(
    verb: &str,
    clips: usize,
    replaced: usize,
    added_scenes: usize,
    report: &EditReport,
) -> String {
    let mut said = vec![format!("{verb} {}", counted(clips, "clip", "clips"))];
    if replaced > 0 {
        said.push(format!("replaced {replaced}"));
    }
    if added_scenes > 0 {
        said.push(format!(
            "added {}",
            counted(added_scenes, "scene", "scenes")
        ));
    }
    let line = said.join(", ");
    match crate::edit_actions::conversions_text(report, true) {
        Some(conversions) => format!("{line}; {conversions}"),
        None => line,
    }
}

fn counted(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// After a block paste, its clips are selected where they landed (decided 2026-12-16),
/// with the anchor on the block's top-left. The Detail View stays on the slot it showed if a
/// clip landed there, and otherwise moves to the first pasted clip, so the selection holds it.
fn select_pasted(
    app: &mut App,
    landed: &[grid::Selection],
    corner: Option<grid::Selection>,
    origin: (usize, usize),
) {
    let project = app.project();
    let grid = crate::selection::SlotGrid::of(project);
    let mut placed: Vec<_> = landed
        .iter()
        .filter_map(|&at| {
            let key = crate::selection::SlotKey::of(project, at)?;
            Some((grid.place(key)?, at, key))
        })
        .collect();
    placed.sort_by_key(|(place, ..)| *place);
    let Some(shown) = corner
        .filter(|c| landed.contains(c))
        .or_else(|| placed.first().map(|(_, at, _)| *at))
    else {
        return;
    };
    let members = placed.iter().map(|(_, _, key)| *key).collect();
    let anchor = grid.key_at(origin.0, origin.1);
    crate::update::grid_actions::update(app, grid::Action::Select(shown.track, shown.slot));
    app.selection.clips.set(members, anchor);
}

/// ⌘D: the selected clip, or every clip of the selection as a block, copied directly below and
/// replacing what is there (decided 2026-12-16), as one undo step. The copies
/// are selected afterwards, so ⌘D again continues the chain (Live 12, 2026-12-16).
pub(crate) fn duplicate(app: &mut App) {
    if app.selection.clip.is_none() && app.selection.group_slots(app.project()).is_none() {
        crate::track_clipboard::duplicate(app);
        return;
    }
    match reach(app) {
        None => {}
        Some(Reach::One(sel)) => {
            if selected_clip(app).is_some() {
                duplicate_slot(app, sel);
            }
        }
        Some(Reach::Several(placed)) => {
            duplicate_slots(app, &placed);
        }
        // The members' clips land one scene down, and the group's slot there is selected,
        // which reaches the copies, folded or not.
        Some(Reach::Group { group, row, placed }) => {
            if !duplicate_slots(app, &placed) {
                return;
            }
            crate::update::grid_actions::update(
                app,
                grid::Action::SelectColumn(
                    crate::selection::ColumnOwner::Group(group),
                    Some(row + 1),
                ),
            );
        }
    }
}

/// One clip: the engine owns the copy and any scene it adds at the end, so the GUI submits one
/// atomic edit and refreshes the whole grid; the copy is selected.
fn duplicate_slot(app: &mut App, sel: grid::Selection) {
    cancel_rename(app);
    let duplicated = execute_structural_edit(
        app,
        Command::Edit(ProjectEdit::DuplicateClip {
            track: sel.track,
            slot: sel.slot,
        }),
    );
    if duplicated {
        crate::update::grid_actions::update(app, grid::Action::Select(sel.track, sel.slot + 1));
    }
}

/// The clips among the selected slots, each copied as many scenes down as the selection's
/// bounding box is tall, empty selected slots counted: the block lands directly below itself and
/// keeps its layout. Its empty slots land nothing, so what is under them stays (Live 12,
/// 2026-12-16). Nothing happens when no selected slot holds a clip. True once the copies landed.
fn duplicate_slots(app: &mut App, placed: &[((usize, usize), grid::Selection)]) -> bool {
    let (Some(top), Some(bottom), Some(left)) = (
        placed.iter().map(|(_, at)| at.slot).min(),
        placed.iter().map(|(_, at)| at.slot).max(),
        placed.iter().map(|((column, _), _)| *column).min(),
    ) else {
        return false;
    };
    let rows = bottom - top + 1;
    let project = app.project();
    let clips: Vec<_> = placed
        .iter()
        .map(|(_, at)| *at)
        .filter(|at| project.clip(at.track, at.slot).is_some())
        .collect();
    if clips.is_empty() {
        return false;
    }
    let landed: Vec<_> = clips
        .iter()
        .map(|at| grid::Selection {
            track: at.track,
            slot: at.slot + rows,
        })
        .collect();
    let replaced = landed
        .iter()
        .filter(|at| project.clip(at.track, at.slot).is_some())
        .count();
    let scenes = project.scenes.len();
    let corner = app.selection.clip.map(|at| grid::Selection {
        track: at.track,
        slot: at.slot + rows,
    });
    cancel_rename(app);
    if !execute_structural_edit(
        app,
        Command::Edit(ProjectEdit::DuplicateClips {
            clips: clips.iter().map(|at| (at.track, at.slot)).collect(),
            rows,
        }),
    ) {
        return false;
    }
    select_pasted(app, &landed, corner, (left, top + rows));
    let added = app.project().scenes.len().saturating_sub(scenes);
    // Duplicate stays on each clip's track, so it converts nothing and strands nothing.
    let line = block_line(
        "Duplicated",
        landed.len(),
        replaced,
        added,
        &EditReport::default(),
    );
    app.status.show(line, crate::status::Severity::Notice);
    true
}

/// Delete or Backspace: the selected clip, or every clip of the selection, in one undo step.
/// Empty slots are skipped and no slot moves (Live 12, 2026-12-16); the same slots stay selected.
pub(crate) fn delete(app: &mut App) {
    match reach(app) {
        None => {}
        Some(Reach::One(sel)) => {
            if selected_clip(app).is_some() {
                delete_slot(app, sel);
            }
        }
        Some(Reach::Several(placed) | Reach::Group { placed, .. }) => {
            delete_slots(app, &placed, false);
        }
    }
}

/// Deletes the clips among `placed` as one edit: one clip as Delete Clip, several as Delete
/// Clips (or Cut Clips). False when none holds a clip or the engine refuses.
fn delete_slots(app: &mut App, placed: &[((usize, usize), grid::Selection)], cut: bool) -> bool {
    let clips: Vec<_> = placed
        .iter()
        .map(|(_, at)| *at)
        .filter(|at| app.project().clip(at.track, at.slot).is_some())
        .collect();
    match clips.as_slice() {
        [] => false,
        &[one] => delete_slot(app, one),
        _ => {
            cancel_rename(app);
            execute_structural_edit(
                app,
                Command::Edit(ProjectEdit::DeleteClips {
                    clips: clips.iter().map(|at| (at.track, at.slot)).collect(),
                    cut,
                }),
            )
        }
    }
}

fn delete_slot(app: &mut App, sel: grid::Selection) -> bool {
    // A refused message left open elsewhere closes too, so the next field opens as a name.
    cancel_rename(app);
    execute_structural_edit(
        app,
        Command::Edit(ProjectEdit::DeleteClip {
            track: sel.track,
            slot: sel.slot,
        }),
    )
}

/// Starts in-place renaming of the selected clip, with its current name as the draft. Any cell
/// field still open (a refused message left after a click elsewhere) closes first, so the name
/// field opens as a name, with no outline. Over a selection of several slots the name typed
/// goes to every selected clip (decided 2026-12-16; Live 12 did so on 2026-12-20). When the
/// selected slot itself is empty, the field opens on the selection's last clip in reading
/// order, scene by scene and left to right, where Live 12 opened it in the one case seen
/// (2026-12-20).
pub(crate) fn begin_rename(app: &mut App) {
    cancel_rename(app);
    crate::header_actions::cancel_rename(app);
    let Some(corner) = app.selection.clip else {
        return;
    };
    let project = app.project();
    let clips: Vec<_> = match reach(app) {
        Some(Reach::Several(placed)) => placed
            .into_iter()
            .filter(|(_, at)| project.clip(at.track, at.slot).is_some())
            .collect(),
        _ => Vec::new(),
    };
    let field = if project.clip(corner.track, corner.slot).is_some() {
        Some(corner)
    } else {
        clips
            .iter()
            .max_by_key(|((column, row), _)| (*row, *column))
            .map(|(_, at)| *at)
    };
    let Some(field) = field else {
        return;
    };
    let draft = project
        .clip(field.track, field.slot)
        .map(|clip| clip.name.clone())
        .unwrap_or_default();
    let together = clips
        .iter()
        .filter_map(|(_, at)| crate::selection::SlotKey::of(project, *at))
        .collect();
    app.clip_actions.draft = draft;
    app.clip_actions.together = together;
    app.clip_actions.renaming = Some(field);
    app.control_focus.clear();
}

/// `/` on a selected empty slot of a clip track opens the cell's field holding the slash, with
/// the cursor after it (decided 2026-12-13). Live has no such key; its
/// double-click, which makes an empty clip, is unchanged. Elsewhere `/` does nothing.
pub(crate) fn begin_message(app: &mut App) -> iced::Task<crate::messages::Message> {
    let Some(sel) = app.selection.clip else {
        return iced::Task::none();
    };
    let empty = app
        .project()
        .track(sel.track)
        .filter(|track| !track.is_group())
        .and_then(|track| track.clip_slot(sel.slot))
        .is_some_and(|slot| slot.clip.is_none());
    if !empty {
        return iced::Task::none();
    }
    crate::header_actions::cancel_rename(app);
    app.clip_actions.renaming = Some(sel);
    app.control_focus.clear();
    app.clip_actions.field = CellField::Message;
    app.clip_actions.draft = "/".into();
    app.clip_actions.refused = false;
    // Focusing a text field puts its cursor at the end, after the slash.
    iced::widget::operation::focus(rename_editor_id())
}

/// Id of the grid's rename text field.
pub(crate) fn rename_editor_id() -> iced::widget::Id {
    iced::widget::Id::new("clip-rename")
}

/// Puts the cursor in the rename editor with the whole name selected, as Live does.
pub(crate) fn focus_rename_editor() -> iced::Task<crate::messages::Message> {
    iced::Task::batch([
        iced::widget::operation::focus(rename_editor_id()),
        iced::widget::operation::select_all(rename_editor_id()),
    ])
}

/// Keeps the typed name when something else in the grid is clicked mid-rename. A refused
/// message stays open with its text and outline, so the click-away loses nothing; the status bar
/// already says why.
pub(crate) fn commit_draft(app: &mut App) {
    if app.clip_actions.renaming.is_some() {
        let name = app.clip_actions.draft.clone();
        commit_rename(app, name);
        if app.clip_actions.refused {
            return;
        }
        // A name the engine rejects must not leave the editor stuck open.
        cancel_rename(app);
    }
}

/// Closes the cell field, whichever kind it was, so the next one starts as a name field with no
/// refusal showing.
pub(crate) fn cancel_rename(app: &mut App) {
    app.clip_actions.renaming = None;
    app.clip_actions.field = CellField::Name;
    app.clip_actions.refused = false;
    app.clip_actions.together.clear();
}

/// Commits the name, or the message; the edit mode ends only once the engine accepts it.
pub(crate) fn commit_rename(app: &mut App, name: String) {
    if app.clip_actions.field == CellField::Message {
        commit_message(app, name);
        return;
    }
    let Some(sel) = app.clip_actions.renaming else {
        return;
    };
    // The field's own clip first, then the rest of the selection it opened over, wherever
    // those slots stand now; one that no longer holds a clip drops out.
    let project = app.project();
    let mut clips = vec![(sel.track, sel.slot)];
    clips.extend(
        app.clip_actions
            .together
            .iter()
            .filter_map(|key| key.resolve(project))
            .filter(|at| project.clip(at.track, at.slot).is_some())
            .map(|at| (at.track, at.slot))
            .filter(|at| *at != (sel.track, sel.slot)),
    );
    let edit = match clips.as_slice() {
        &[(track, slot)] => ProjectEdit::RenameClip { track, slot, name },
        _ => ProjectEdit::RenameClips { clips, name },
    };
    if run_edit(app, Command::Edit(edit)) {
        app.clip_actions.renaming = None;
        app.clip_actions.together.clear();
    }
}

/// Makes the typed message a clip in the empty slot, in one undo step. Nothing typed past the
/// slash leaves the slot empty, as Escape does. A refused message keeps its text, outlined.
fn commit_message(app: &mut App, text: String) {
    let Some(sel) = app.clip_actions.renaming else {
        return;
    };
    if matches!(text.trim(), "" | "/") {
        cancel_rename(app);
        return;
    }
    let accepted = crate::edit_actions::run_edit_said(
        app,
        Command::Edit(ProjectEdit::CreateMessageClip {
            track: sel.track,
            slot: sel.slot,
            text,
        }),
        "Message",
    );
    if accepted {
        cancel_rename(app);
    } else {
        app.clip_actions.refused = true;
    }
}

/// The grid's in-place field for the slot being renamed, or the empty slot being typed into:
/// Enter keeps the text, Escape (the app-wide cancel) drops it. A clip with no name shows its
/// message as the placeholder, as its cell does.
pub(crate) fn rename_editor<'a>(app: &'a App) -> Option<grid::RenameEditor<'a, Message>> {
    let sel = app.clip_actions.renaming?;
    let draft = app.clip_actions.draft.clone();
    let invalid = app.clip_actions.refused;
    let placeholder = app
        .project()
        .clip(sel.track, sel.slot)
        .map(|clip| clip.label().into_owned())
        .filter(|label| !label.is_empty())
        .unwrap_or_else(|| "Name".into());
    let message = app.clip_actions.field == CellField::Message;
    let editor = move |width: f32| -> Element<'a, Message> {
        let track = message.then_some(sel.track);
        crate::style::input(&app.theme, &placeholder, &draft)
            .completing(crate::completion::of_app(app, track))
            .style(crate::style::field_style(&app.theme, invalid))
            .id(rename_editor_id())
            .on_input(|name| Message::Edit(EditMessage::RenameDraftChanged(name)))
            .on_submit_text(|name| Message::Edit(EditMessage::CommitRenameClip(name.to_owned())))
            .width(Length::Fixed(width))
            .into()
    };
    Some((sel, Rc::new(editor)))
}
