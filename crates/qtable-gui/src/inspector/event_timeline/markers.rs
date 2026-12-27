//! Distinct event, copy-ghost and insert-marker painting.
use super::*;

/// The room between a hit's marker and its pinned-value label, and after the label.
const PIN_GAP: f32 = 3.0;

/// One hit as the pinned-value labels see it: its lane row, its marker's x, and the values it
/// pins as text (None when it follows the Surface, and so carries no label).
pub(super) struct Pinned {
    pub(super) row: usize,
    pub(super) x: f32,
    pub(super) text: Option<String>,
}

/// Where pinned hits' labels go: right of each marker that pins a value, wherever the room
/// before the next hit on its lane (or before `right`, the lanes' right edge) fits the text.
/// A label that doesn't fit is left out rather than overlapping its neighbour. Each item is
/// the label's left edge and text, by the hit's place in `hits`. One sort finds every hit's
/// neighbour, and only a label with room for its first character is measured, so a clip of
/// thousands of hits stays cheap to paint.
pub(super) fn pin_labels(
    hits: &[Pinned],
    right: f32,
    width: impl Fn(&str) -> f32,
) -> Vec<(usize, f32, String)> {
    let mut order: Vec<usize> = (0..hits.len()).collect();
    order.sort_by(|&a, &b| {
        (hits[a].row, hits[a].x)
            .partial_cmp(&(hits[b].row, hits[b].x))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let mut labels = Vec::new();
    for (at, &index) in order.iter().enumerate() {
        let hit = &hits[index];
        let Some(text) = &hit.text else {
            continue;
        };
        // The next hit to the right on the same lane; hits at the same x don't crowd it.
        let next = order[at + 1..]
            .iter()
            .map(|&other| &hits[other])
            .take_while(|other| other.row == hit.row)
            .find(|other| other.x > hit.x)
            .map_or(right, |other| (other.x - MARKER_HALF).min(right));
        let left = hit.x + MARKER_HALF + PIN_GAP;
        if next - left < MIN_LABEL {
            continue;
        }
        if left + width(text) + PIN_GAP <= next {
            labels.push((index, left, text.clone()));
        }
    }
    labels.sort_by_key(|(index, ..)| *index);
    labels
}

/// Narrower than any one character with its trailing gap: no label fits, so none is measured.
const MIN_LABEL: f32 = 4.0 + PIN_GAP;

/// Each hit's label in `clip` on `track`: the values it pins for the variables its path places,
/// in the order the Variables group lists its fields (the Surface's declaration order). A hit that follows
/// the Surface, or pins only variables its path no longer places, has none.
pub(crate) fn pin_texts(
    project: &qtable_engine::model::Project,
    track: qtable_engine::model::TrackId,
    clip: &Clip,
) -> std::rc::Rc<[Option<String>]> {
    clip.events
        .iter()
        .map(|event| pinned_text(project, track, event))
        .collect()
}

/// One hit's label (see `pin_texts`).
pub(super) fn pinned_text(
    project: &qtable_engine::model::Project,
    track: qtable_engine::model::TrackId,
    event: &qtable_engine::model::Event,
) -> Option<String> {
    if event.variables.is_empty() {
        return None;
    }
    let (_, variables) = crate::inspector::hit_path::hit_variables(project, track, event)?;
    let texts: Vec<_> = variables
        .into_iter()
        .filter_map(|variable| {
            event
                .variables
                .get(&variable.key)
                .filter(|value| variable.values.contains(value))
                .map(|value| value.text().into_owned())
        })
        .collect();
    (!texts.is_empty()).then(|| texts.join(" "))
}
#[allow(clippy::too_many_arguments)]
pub(super) fn hit(
    theme: &crate::control::Theme,
    frame: &mut Frame,
    layout: &Layout,
    position: BeatTime,
    top: f32,
    colour: iced::Color,
    selected: bool,
    ghost: bool,
) {
    if !layout.axis.shows(position, MARKER_HALF) {
        return;
    }
    let marker = Rectangle::new(
        Point::new(layout.x(position) - MARKER_HALF, RULER_HEIGHT + top + 6.0),
        Size::new(MARKER_HALF * 2.0, 12.0),
    );
    let fill = if selected {
        theme.chosen_default
    } else {
        colour
    };
    frame.fill_area(
        marker,
        if ghost {
            crate::control::theme::faded(fill, crate::style::detail::DIM_ALPHA)
        } else {
            fill
        },
    );
    let edge = if selected {
        theme.control_foreground
    } else {
        theme.framed(theme.control_background)
    };
    frame.outline(marker, edge, 1.0);
}

/// A grouped lane's hit: a chip on `level` of the lane at `top`, its left edge at the hit's time,
/// reading `label` in the ink that stays legible on its fill.
#[allow(clippy::too_many_arguments)]
pub(super) fn chip(
    theme: &crate::control::Theme,
    frame: &mut Frame,
    layout: &Layout,
    position: BeatTime,
    top: f32,
    level: usize,
    label: &str,
    colour: iced::Color,
    (selected, ghost): (bool, bool),
) {
    use crate::inspector::lane_model::group;
    let x = layout.x(position);
    let width = group::chip_width(label);
    if x > layout.label + layout.span() || x + width < layout.label {
        return;
    }
    let y = RULER_HEIGHT + top + group::chip_top(level);
    let fill = if selected {
        theme.chosen_default
    } else {
        colour
    };
    let alpha = if ghost {
        crate::style::detail::DIM_ALPHA
    } else {
        1.0
    };
    let body = Rectangle::new(Point::new(x, y), Size::new(width, group::CHIP_HEIGHT));
    frame.fill_area(body, crate::control::theme::faded(fill, alpha));
    let edge = if selected {
        theme.control_foreground
    } else {
        theme.framed(theme.control_background)
    };
    frame.outline(body, edge, 1.0);
    frame.fill_text(Text {
        content: label.to_owned(),
        position: Point::new(x + group::CHIP_PAD, y + group::CHIP_HEIGHT / 2.0),
        color: crate::control::theme::faded(crate::control::theme::ink_on(theme, fill), alpha),
        size: iced::Pixels(group::CHIP_TEXT),
        align_y: iced::alignment::Vertical::Center,
        ..Default::default()
    });
}
