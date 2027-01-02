//! Drawing for the grid and master canvases, in the colours of the theme each carries.
use super::{
    CELL_H, CLIP_NAME_INSET, Cell, CellStatus, GAP, Grid, HINT_INSET, HINT_LINE_H, Master,
    PROGRESS_H, SCENE_NAME_INSET, SCENE_NUMBER_INSET, SCENE_NUMBER_ROOM, SELECTION_OUTLINE,
    THIN_OUTLINE, cache, script_mark,
};

use crate::control::pixels::Frame;
use crate::control::theme::{ink_on, shade};
use crate::control::{self, ControlKind, Look, Theme};
pub(super) use crate::outputs::to_colour as colour;
use iced::widget::canvas::Text as CanvasText;
use iced::widget::text::Alignment;
use iced::{Color, Point, Rectangle, Size, alignment};

/// A clip's launch area, darker than its colour; the launch icon's ink is derived from it.
const LAUNCH_SHADE: f32 = 0.78;
/// The follow-action icon, darker still.
const FOLLOW_ICON_SHADE: f32 = 0.35;
const TEXT_SIZE: f32 = crate::style::detail::TEXT_SIZE as f32;

#[cfg(test)]
pub(super) fn row_y(slot: usize) -> f32 {
    super::HEADER_H + slot as f32 * (CELL_H + GAP)
}

/// The longest prefix of `text` whose measured width fits in `width` (at least one character),
/// in the grid's canvas face.
/// `text` cut to `width`; empty when not even its first character fits, so a narrow column
/// draws no label rather than one past its edge.
pub(super) fn fit(text: &str, width: f32) -> String {
    let face = control::measure::Face::canvas(TEXT_SIZE);
    let fitted = control::measure::fit(text, width, face);
    if control::measure::width(&fitted, face) > width {
        String::new()
    } else {
        fitted
    }
}

/// A scene's tempo and signature as its launch cell shows them, after Live's scene column:
/// "90 7/8", "128.5", "5/4"; None when it sets neither.
pub(super) fn scene_meter(scene: &qtable_engine::model::Scene) -> Option<String> {
    let tempo = scene.tempo.map(|t| {
        let text = format!("{:.2}", t.bpm());
        text.trim_end_matches('0').trim_end_matches('.').to_owned()
    });
    let signature = scene
        .time_signature
        .map(|s| format!("{}/{}", s.numerator(), s.denominator()));
    match (tempo, signature) {
        (None, None) => None,
        (tempo, signature) => Some(
            [tempo, signature]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" "),
        ),
    }
}

/// Live shows only the number for a scene unless it has been given a name of its own.
pub(super) fn scene_is_named(name: &str) -> bool {
    let default = name
        .strip_prefix("Scene ")
        .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));
    !name.trim().is_empty() && !default
}

pub(super) fn rect(frame: &mut Frame, area: Rectangle, fill: Color) {
    frame.fill_area(area, fill);
}

/// The gaps after a slot: to the next column, and to the next row.
pub(super) const SLOT_GAPS: Size = Size::new(GAP, GAP);
/// The gap after what runs down a column whole.
pub(super) const COLUMN_GAP: Size = Size::new(GAP, 0.0);

/// The cell of a slot `width` wide with its corner at `at`: the gaps to its neighbours are whole.
pub(super) fn slot(frame: &Frame, at: Point, width: f32) -> Rectangle {
    let area = Rectangle::new(at, Size::new(width, CELL_H));
    frame.pixels().cell(area, SLOT_GAPS)
}

/// The square at the left of a slot that launches it.
pub(super) fn launch_square(slot: Rectangle) -> Rectangle {
    Rectangle::new(slot.position(), Size::new(CELL_H, slot.height))
}

pub(super) fn outline(frame: &mut Frame, area: Rectangle, color: Color, width: f32) {
    frame.outline(area, color, width);
}

/// Text vertically centred on `y`; right-aligned when `right` is set.
pub(super) fn label(frame: &mut Frame, content: String, x: f32, y: f32, color: Color, right: bool) {
    frame.fill_text(CanvasText {
        content,
        position: Point::new(x, y),
        color,
        size: iced::Pixels(TEXT_SIZE),
        align_x: if right {
            Alignment::Right
        } else {
            Alignment::Left
        },
        align_y: alignment::Vertical::Center,
        ..CanvasText::default()
    });
}

/// Launch and stop glyphs are control kinds; the grid supplies playback colours.
pub(super) fn triangle(frame: &mut Frame, area: Rectangle, color: Color) {
    launch_icon(frame, area, color, false);
}

fn launch_icon(frame: &mut Frame, area: Rectangle, color: Color, follow_enabled: bool) {
    let launch = control::Launch {
        follow: follow_enabled,
    };
    launch.paint(frame, area, &Look::glyph(Color::TRANSPARENT, color));
}

/// A 20 px button square holding a small centred stop square.
pub(super) fn stop_button(frame: &mut Frame, area: Rectangle, background: Color, color: Color) {
    control::Stop.paint(frame, area, &Look::glyph(background, color));
}

pub(super) fn scene_icon(m: &Master<'_>, id: qtable_engine::model::SceneId) -> Color {
    if m.queued_follow_scene == Some(id) {
        if m.blink_on {
            m.theme.chosen_play
        } else {
            m.theme.clip_text
        }
    } else if m.last_triggered_scene == Some(id) {
        m.theme.chosen_play
    } else {
        m.theme.label_ink
    }
}

/// A scene cell's fill, which the cell's text layer paints and its follow bar's ink is taken
/// from.
pub(super) fn scene_fill(m: &Master<'_>, row: usize, id: qtable_engine::model::SceneId) -> Color {
    if m.selected_scenes.contains(&id) {
        m.theme.selection_background
    } else if m
        .cell
        .is_some_and(|c| c.owner == crate::selection::ColumnOwner::Track(m.main.id) && c.row == row)
    {
        if m.cell.is_some_and(|c| c.active) {
            m.theme.selection_background
        } else {
            m.theme.selection_inactive
        }
    } else {
        m.theme.slot_background
    }
}

/// The bar along a playing slot's or a scene's bottom edge: `PROGRESS_H` high, growing from
/// the left to `progress` of the cell's width.
pub(super) fn progress_rect(cell: Rectangle, progress: f32) -> Rectangle {
    Rectangle::new(
        Point::new(cell.x, cell.y + cell.height - PROGRESS_H),
        Size::new(cell.width * progress.clamp(0.0, 1.0), PROGRESS_H),
    )
}

pub(super) fn progress_bar(frame: &mut Frame, cell: Rectangle, progress: f32, ink: Color) {
    rect(frame, progress_rect(cell, progress), ink);
}

/// The pending scene follow action's bar in the Main column: its row, its width in whole px
/// (the overlay's key, so the overlay redraws once a pixel), and its ink.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct SceneBar {
    pub row: usize,
    pub width: u32,
    pub ink: Color,
}

impl SceneBar {
    pub(super) fn of(m: &Master<'_>) -> Option<Self> {
        let (scene, progress) = m.scene_follow.filter(|_| !m.status_row)?;
        let row = m.scenes.iter().position(|s| s.id == scene)?;
        let width = ((m.width - GAP) * progress.clamp(0.0, 1.0)).floor() as u32;
        Some(Self {
            row,
            width,
            ink: m.theme.scene_progress(scene_fill(m, row, scene)),
        })
    }

    pub(super) fn cell(&self, m: &Master<'_>) -> Rectangle {
        Rectangle::new(
            Point::new(0.0, m.header_h + self.row as f32 * (CELL_H + GAP)),
            Size::new(m.width - GAP, CELL_H),
        )
    }

    pub(super) fn draw(&self, m: &Master<'_>, frame: &mut Frame) {
        let cell = self.cell(m);
        let progress = self.width as f32 / cell.width;
        let drawn = slot(frame, cell.position(), cell.width);
        progress_bar(frame, drawn, progress, self.ink);
    }
}

pub(super) fn master(m: &Master<'_>, frame: &mut Frame, names: &cache::Names) {
    let w = m.width - GAP;
    rect(
        frame,
        Rectangle::new(Point::ORIGIN, frame.size()),
        m.theme.surface_area,
    );
    let col = m.column();
    let selection = crate::selection::SelectionView {
        models: &[],
        tracks: &[],
        owner: m.owner,
        cell: m.cell,
        clip: m.clip,
        scene: m.selected_scene,
    };
    let look = super::header::look(
        &m.theme,
        &col,
        &super::header::HeaderFacts::main(&m.theme, m.main),
        &selection,
    );
    super::header::draw(frame, &m.theme, &col, 0.0, &look, names);
    super::header::sine(frame, &m.theme, &col, 0.0, &m.moved);
    for (si, scene) in m.scenes.iter().enumerate() {
        let id = scene.id;
        let name = &scene.name;
        let y = m.header_h + si as f32 * (CELL_H + GAP);
        let area = slot(frame, Point::new(0.0, y), w);
        rect(frame, area, scene_fill(m, si, id));
        let launch = launch_square(area);
        if m.queued_follow_scene == Some(id) {
            // As observed in Live 12.1 on 2026-12-11, the destination's launch triangle
            // alternated green and dark while its follow action was pending. When the pulse
            // starts was not observed; qtable pulses from launch.
            rect(frame, launch, m.theme.launch_active);
        }
        triangle(frame, launch, scene_icon(m, id));
        let selected = m.selected_scenes.contains(&id) || m.selected_scene == Some(id);
        let (text_ink, quiet_ink) = if selected {
            (m.theme.clip_text, m.theme.clip_text)
        } else {
            (m.theme.control_foreground, m.theme.label_ink)
        };
        let centre = y + CELL_H / 2.0;
        // The scene's tempo and signature sit right, before its number, in a quieter ink; the
        // name takes what room is left.
        let room = w - CELL_H - SCENE_NAME_INSET - SCENE_NUMBER_ROOM;
        let meter = scene_meter(scene).map(|meter| names.fit(&meter, room));
        let meter_w = meter.as_deref().map_or(0.0, |meter| {
            control::measure::width(meter, control::measure::Face::canvas(TEXT_SIZE))
                + SCENE_NAME_INSET * 2.0
        });
        if let Some(meter) = meter {
            label(frame, meter, w - SCENE_NUMBER_ROOM, centre, quiet_ink, true);
        }
        let name_room = room + SCENE_NAME_INSET - meter_w;
        if scene_is_named(name) && name_room >= TEXT_SIZE {
            label(
                frame,
                names.fit(name, name_room),
                CELL_H + SCENE_NAME_INSET,
                centre,
                text_ink,
                false,
            );
        }
        label(
            frame,
            (si + 1).to_string(),
            w - SCENE_NUMBER_INSET,
            centre,
            text_ink,
            true,
        );
        if selected {
            outline(frame, area, m.theme.selection_background, SELECTION_OUTLINE);
        }
    }
    super::header::tint(
        &m.theme,
        frame,
        &col,
        0.0,
        (frame.height() - m.header_h).max(0.0),
        &look,
    );
}

/// Short lines, so the hint fits the empty space beside a few tracks.
const ADD_TRACK_HINT: [&str; 3] = [
    "Drop a device here,",
    "double-click or ⌘T",
    "to add a track",
];

pub(super) fn grid_base(g: &Grid<'_>, frame: &mut Frame, names: &cache::Names) {
    rect(
        frame,
        Rectangle::new(Point::ORIGIN, frame.size()),
        g.theme.desktop,
    );
    let body_h = (frame.height() - g.layout.header_h).max(0.0);
    for (ci, col) in g.layout.columns.iter().enumerate() {
        let x = g.layout.xs[ci];
        let width = col.width;
        let body = Rectangle::new(Point::new(x, g.layout.header_h), Size::new(width, body_h));
        let body = frame.pixels().cell(body, COLUMN_GAP);
        rect(frame, body, g.theme.surface_area);
        let Some(track) = col.index.and_then(|index| g.tracks.get(index)) else {
            continue;
        };
        let look = super::header::look(
            &g.theme,
            col,
            &super::header::HeaderFacts::track(track),
            &g.selection_view(),
        );
        super::header::draw(frame, &g.theme, col, x, &look, names);
        super::header::sine(frame, &g.theme, col, x, &g.moved);
        let Some(ti) = col.track() else { continue };
        for (si, cell) in g.cells[ti].iter().enumerate() {
            clip_slot(
                &g.theme,
                frame,
                cell,
                Point::new(x, g.layout.header_h + si as f32 * (CELL_H + GAP)),
                width,
                names,
            );
        }
    }
    if !g.status_row {
        // Like Live's "Drop Files and Devices Here": a hint in the space after the last track.
        for (i, line) in ADD_TRACK_HINT.iter().enumerate() {
            let y = g.layout.header_h + CELL_H / 2.0 + i as f32 * HINT_LINE_H;
            label(
                frame,
                line.to_string(),
                g.layout.end() + HINT_INSET,
                y,
                g.theme.surface_hint,
                false,
            );
        }
    }
    if let Some(row) =
        super::scene_area::selected_row(g.selected, g.selected_scene, g.cell, g.scenes)
    {
        let row = Rectangle::new(
            Point::new(0.0, g.layout.header_h + row as f32 * (CELL_H + GAP)),
            Size::new(frame.width(), CELL_H),
        );
        let row = frame.pixels().cell(row, Size::new(0.0, GAP));
        rect(frame, row, g.theme.row_tint());
    }
    for (ci, col) in g.layout.columns.iter().enumerate() {
        let Some(track) = col.index.and_then(|index| g.tracks.get(index)) else {
            continue;
        };
        let look = super::header::look(
            &g.theme,
            col,
            &super::header::HeaderFacts::track(track),
            &g.selection_view(),
        );
        super::header::tint(&g.theme, frame, col, g.layout.xs[ci], body_h, &look);
    }
}

pub(super) fn grid_overlay(g: &Grid<'_>, frame: &mut Frame) {
    for (ci, col) in g.layout.columns.iter().enumerate() {
        let x = g.layout.xs[ci];
        if let Some(gi) = col.group_track() {
            let folded = g.tracks.get(gi).is_some_and(|group| group.fold_state);
            super::group_column::slots(frame, g, col, x, folded);
            continue;
        }
        let Some(ti) = col.track() else { continue };
        for (si, cell) in g.cells[ti].iter().enumerate() {
            clip_overlay(
                &g.theme,
                frame,
                cell,
                Point::new(x, g.layout.header_h + si as f32 * (CELL_H + GAP)),
                col.width,
                g.blink_on,
                g.stop_feedback(&[ti], si),
            );
        }
    }
}

pub(super) fn clip_slot(
    theme: &Theme,
    frame: &mut Frame,
    cell: &Cell<'_>,
    at: Point,
    width: f32,
    names: &cache::Names,
) {
    let area = slot(frame, at, width);
    // A column too narrow for names keeps the launch buttons alone.
    let named = super::narrow::Fit::at(width).shows(super::narrow::Part::ClipNames);
    let script = cell.script.filter(|_| named);
    let room = if named {
        // The name gives way to a script's mark.
        let right = script.map_or(CLIP_NAME_INSET, script_mark::Mark::width);
        (width - CELL_H - CLIP_NAME_INSET - right).max(0.0)
    } else {
        0.0
    };
    let launch = launch_square(area);
    if let Some(clip) = cell.clip.filter(|clip| !clip.active) {
        // Clip Activator off: dark grey with a dim name, and an empty slot's stop button in
        // place of the launch triangle (Live 12.1, observed 2026-12-15).
        rect(frame, area, theme.slot_background);
        rect(frame, area, theme.deactivated_clip);
        stop_button(frame, launch, theme.slot_well, theme.label_ink);
        label(
            frame,
            names.fit(&clip.label(), room),
            at.x + CELL_H + CLIP_NAME_INSET,
            at.y + CELL_H / 2.0,
            theme.deactivated_clip_foreground,
            false,
        );
        if let Some(mark) = script {
            script_mark::draw(frame, theme, area, mark, theme.deactivated_clip_foreground);
        }
    } else if let Some(clip) = &cell.clip {
        let base = colour(clip.colour);
        rect(frame, area, base);
        rect(frame, launch, shade(base, LAUNCH_SHADE));
        let follow_enabled = clip.follow_actions.actions.enabled;
        launch_icon(
            frame,
            launch,
            if follow_enabled {
                shade(base, FOLLOW_ICON_SHADE)
            } else {
                ink_on(theme, shade(base, LAUNCH_SHADE))
            },
            follow_enabled,
        );
        label(
            frame,
            names.fit(&clip.label(), room),
            at.x + CELL_H + CLIP_NAME_INSET,
            at.y + CELL_H / 2.0,
            ink_on(theme, base),
            false,
        );
        if let Some(mark) = script {
            script_mark::draw(frame, theme, area, mark, ink_on(theme, base));
        }
    } else {
        rect(frame, area, theme.slot_background);
        if cell.stop_button {
            stop_button(frame, launch, theme.slot_well, theme.label_ink);
        }
    }
}

/// The play icon of a follow-queued slot pulses between Live's play green and
/// the dark icon colour; other slots keep their usual icon.
pub(super) fn pulsing_icon(theme: &Theme, cell: &Cell<'_>, blink_on: bool) -> Option<Color> {
    cell.follow_queued.then_some(if blink_on {
        theme.chosen_play
    } else {
        theme.clip_text
    })
}

fn clip_overlay(
    theme: &Theme,
    frame: &mut Frame,
    cell: &Cell<'_>,
    at: Point,
    width: f32,
    blink_on: bool,
    stopping: Option<bool>,
) {
    let area = slot(frame, at, width);
    if let Some(clip) = &cell.clip {
        let launch = launch_square(area);
        let pulse = pulsing_icon(theme, cell, blink_on);
        // The square of a selected clip, or of the one its track's title keeps marked.
        let marked = if cell.ghost {
            Some(theme.selection_inactive)
        } else {
            cell.selected.then_some(theme.selection_background)
        };
        match cell.status {
            CellStatus::Triggered if blink_on => {
                outline(frame, area, theme.clip_text_light, SELECTION_OUTLINE)
            }
            CellStatus::Playing(progress) => {
                rect(frame, launch, theme.launch_active);
                triangle(frame, launch, pulse.unwrap_or(theme.chosen_play));
                progress_bar(frame, area, progress, theme.clip_text_light);
            }
            CellStatus::Stopped if !clip.active => {
                if let Some(ground) = marked {
                    stop_button(frame, launch, ground, theme.clip_text);
                }
            }
            CellStatus::Stopped => {
                if let Some(icon) = pulse {
                    rect(frame, launch, theme.launch_active);
                    triangle(frame, launch, icon);
                } else if let Some(ground) = marked {
                    rect(frame, launch, ground);
                    launch_icon(
                        frame,
                        launch,
                        theme.clip_text,
                        clip.follow_actions.actions.enabled,
                    );
                }
            }
            CellStatus::Triggered => {}
        }
    }
    if cell.ghost {
        if cell.clip.is_none() {
            rect(frame, area, theme.selection_inactive);
            if cell.stop_button {
                stop_button(
                    frame,
                    launch_square(area),
                    theme.selection_inactive,
                    theme.clip_text,
                );
            }
        }
        outline(frame, area, theme.selection_inactive, THIN_OUTLINE);
    } else if cell.selected {
        if cell.clip.is_none() {
            rect(frame, area, theme.selection_background);
            if cell.stop_button {
                stop_button(
                    frame,
                    launch_square(area),
                    theme.selection_background,
                    theme.clip_text,
                );
            }
        }
        outline(frame, area, theme.selection_background, SELECTION_OUTLINE);
    }
    // Paint after selection so the fired square remains visible in a selected scene. A
    // deactivated clip's square fires as an empty slot's does: launching it is a stop.
    let stop_square = match cell.clip {
        None => cell.stop_button,
        Some(clip) => !clip.active,
    };
    if let Some(on) = stopping
        && stop_square
    {
        stop_button(
            frame,
            launch_square(area),
            if cell.ghost {
                theme.selection_inactive
            } else if cell.selected {
                theme.selection_background
            } else {
                theme.slot_well
            },
            if on {
                theme.chosen_play
            } else {
                theme.clip_text
            },
        );
    }
}
