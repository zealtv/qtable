//! The menus of the clip editor's content: a point, a hit, empty lane space and a time
//! selection, in both canvases. One table says which rows each shows and in what order, so the
//! six menus cannot drift apart. What was clicked (`Clicked`) and the kind of lane pick the
//! rows; passing state (an empty clipboard, no envelope) only dims. Every row runs the path its
//! key or button already uses (`event_editor::menu`).
use super::{Entry, command};
use crate::app::App;
use crate::clip_shortcuts::Shortcut;
use crate::control::Glyph;
use crate::info::Id;
use crate::inspector::event_editor::lanes::Identity;
use crate::inspector::event_editor::menu::{Clicked, ContentCommand, ContentTarget};
use crate::inspector::event_editor::{Action, shapes};
use crate::inspector::lane_kind;
use crate::inspector::lane_model::EnvelopeRow;
use crate::messages::Message;
use qtable_engine::model::{Axis, Figure, Shape, Way};

/// A row that runs `command` on this menu's target.
fn row(
    target: &ContentTarget,
    label: &'static str,
    shortcut: &'static str,
    run: ContentCommand,
    info: Id,
    enabled: bool,
) -> Entry {
    command(
        label,
        shortcut,
        Message::Inspector(crate::inspector::Message::Timeline(Action::ContentCommand(
            target.clone(),
            run,
        ))),
        info,
        enabled,
    )
}

/// How the lane goes through the point that was clicked, and through all that are selected with it,
/// where its control offers a choice. The one that they all have is checked.
fn ways(app: &App, target: &ContentTarget) -> Vec<Entry> {
    let Identity::Envelope(argument) = &target.lane else {
        return Vec::new();
    };
    let project = app.project();
    let held = project
        .track(target.key.track)
        .and_then(|track| track.lane_numbers(&project.definitions, argument).ok());
    let kind = held.and_then(|held| held.kind);
    let Some(choice) = kind.and_then(|kind| lane_kind::of(kind).choice()) else {
        return Vec::new();
    };
    let clip = project.clip(target.key.track, target.key.slot);
    let mut lanes = clip.iter().flat_map(|clip| &clip.lanes);
    let Some(lane) = lanes.find_map(|l| l.envelope().filter(|e| e.target == *argument)) else {
        return Vec::new();
    };
    let selected = app.clip_view.editor.content.iter();
    let selected = selected.flat_map(|selection| &selection.points);
    let selected = selected.filter(|(target, _)| target == argument);
    let has: Vec<Way> = selected
        .filter_map(|(_, index)| Some(lane.points.get(*index)?.way))
        .collect();
    let coloured = kind.is_some_and(|kind| lane_kind::of(kind).painted());
    let ways = kind.map_or(&[][..], |kind| kind.ways());
    ways.iter()
        .map(|&way| {
            let word = (choice.word)(way);
            let info = match way {
                Way::Plain if coloured => Id::PointDirect,
                Way::Plain => Id::PointCorner,
                Way::Smooth => Id::PointSmooth,
                Way::Rgb => Id::PointRgb,
                Way::WheelShort => Id::PointWheelShort,
                Way::WheelLong => Id::PointWheelLong,
            };
            let mut entry = row(target, word, "", ContentCommand::Way(way), info, true);
            if let Entry::Command { checked, .. } = &mut entry {
                *checked = !has.is_empty() && has.iter().all(|has| *has == way);
            }
            entry
        })
        .collect()
}

fn glyph(shape: Shape) -> Glyph {
    match shape {
        Shape::Sine => Glyph::ShapeSine,
        Shape::Triangle => Glyph::ShapeTriangle,
        Shape::SawDown => Glyph::ShapeSawDown,
        Shape::SawUp => Glyph::ShapeSawUp,
        Shape::Square => Glyph::ShapeSquare,
        Shape::RampIn => Glyph::ShapeRampIn,
        Shape::RampOut => Glyph::ShapeRampOut,
    }
}

fn figure_glyph(figure: Figure) -> Glyph {
    match figure {
        Figure::Circle => Glyph::FigureCircle,
        Figure::Line => Glyph::FigureLine,
        Figure::Eight => Glyph::FigureEight,
    }
}

/// The rows for `target`, in Live's order: editing, Clear Envelope, Draw Mode, Insert Shape
/// with Simplify, then qtable's way back to the device. A group with no rows brings no
/// separator.
pub(crate) fn content_entries(app: &App, target: &ContentTarget) -> Vec<Entry> {
    let clicked = target.clicked;
    let selection = clicked == Clicked::TimeSelection;
    let item = matches!(clicked, Clicked::Point | Clicked::Hit);
    let editor = &app.clip_view.editor;
    let track = target.key.track;

    let mut editing = Vec::new();
    let mut keyed = |label, shortcut, key, info, enabled| {
        editing.push(row(
            target,
            label,
            shortcut,
            ContentCommand::Key(key),
            info,
            enabled,
        ));
    };
    if selection {
        keyed("Cut", "⌘X", Shortcut::Cut, Id::CutContent, true);
    }
    if selection || item {
        keyed("Copy", "⌘C", Shortcut::Copy, Id::CopyContent, true);
    }
    keyed(
        "Paste",
        "⌘V",
        Shortcut::Paste,
        Id::PasteContent,
        editor.clipboard.is_some(),
    );
    if selection {
        keyed(
            "Duplicate",
            "⌘D",
            Shortcut::Duplicate,
            Id::DuplicateContent,
            true,
        );
    }
    if selection || item {
        keyed("Delete", "Del", Shortcut::Delete, Id::DeleteContent, true);
    }

    let ways = match clicked {
        Clicked::Point => ways(app, target),
        _ => Vec::new(),
    };

    let mut clear = Vec::new();
    let mut shapes_group = Vec::new();
    if let Identity::Envelope(argument) = &target.lane {
        let has_envelope = app
            .project()
            .track(track)
            .and_then(|t| {
                t.slots
                    .get(target.key.slot)?
                    .clip
                    .as_ref()?
                    .lanes
                    .iter()
                    .filter_map(|l| l.envelope())
                    .find(|e| e.target == *argument)
                    .map(|_| ())
            })
            .is_some();
        clear.push(row(
            target,
            "Clear Envelope",
            "",
            ContentCommand::ClearEnvelope,
            Id::ClearEnvelope,
            has_envelope,
        ));
        // Choice and switch lanes hold a value: Simplify works on them, shapes don't.
        let lane = editor.pressed_row(&EnvelopeRow::of_argument(app.project(), track, argument));
        let kind = lane.row.lane.kind.map(lane_kind::of);
        let figures = kind.and_then(|kind| kind.figures());
        let insert = |label, command, info, lead| {
            let mut entry = row(target, label, "", command, info, true);
            if let Entry::Command { glyph, .. } = &mut entry {
                *glyph = Some(lead);
            }
            entry
        };
        if let Some(figures) = figures {
            shapes_group.push(Entry::Heading(figures.heading));
            for &figure in figures.all {
                let command = ContentCommand::Figure(figure);
                let lead = figure_glyph(figure);
                shapes_group.push(insert(figure.name(), command, Id::InsertFigure, lead));
            }
        }
        if lane.axis != Axis::Discrete {
            let headings = kind.map_or(&[][..], |kind| kind.shape_headings());
            let heading = headings.get(lane.row.number).copied();
            shapes_group.push(Entry::Heading(heading.unwrap_or("Insert Shape")));
            for shape in Shape::ALL {
                let command = ContentCommand::Shape(shape);
                shapes_group.push(insert(shape.name(), command, Id::InsertShape, glyph(shape)));
            }
        }
        if matches!(clicked, Clicked::Space | Clicked::TimeSelection) {
            shapes_group.push(row(
                target,
                "Simplify Envelope",
                "",
                ContentCommand::Simplify,
                Id::SimplifyEnvelope,
                shapes::can_simplify(app),
            ));
        }
    }

    let mut draw = command(
        "Draw Mode",
        "B",
        Message::ToggleDrawMode,
        Id::DrawMode,
        true,
    );
    if let Entry::Command { checked, .. } = &mut draw {
        *checked = editor.draw.on;
    }

    let device = match &target.lane {
        Identity::Event(definition) => {
            let defined = app.project().event(track, definition).is_some();
            super::go_to_device_entry(track, Some(definition.clone()), defined, false)
        }
        Identity::Envelope(argument) => {
            vec![super::go_to_parameter_entry(app, track, argument.clone())]
        }
        // A message lane has no device to go to.
        Identity::Message(_) => Vec::new(),
    };

    let mut entries = Vec::new();
    for group in [editing, ways, clear, vec![draw], shapes_group, device] {
        if group.is_empty() {
            continue;
        }
        if !entries.is_empty() {
            entries.push(Entry::Separator);
        }
        entries.extend(group);
    }
    entries
}
