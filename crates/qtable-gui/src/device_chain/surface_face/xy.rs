//! The XY pad of a parameter: one control over two neighbouring arguments, with their two numbers in
//! its lower corners. A hand on the pad sets both arguments in one message; an arrow key, or a number,
//! sets its own.
use super::collapsed::{self, FaceField};
use super::{Action, run, surface};
use crate::app::App;
use crate::control::double_click::on_double_click_in;
use crate::control::measure::{self, Face};
use crate::control::pass_through::PassThrough;
use crate::control::widgets::FIGURE_PADDING;
use crate::control::xy_path::Course;
use crate::control::{Nudge, Number, SizeRole, XyPad, xy_pad};
use crate::control_focus::View;
use crate::drafts::{Control, ControlId, DraftKey, SurfaceField};
use crate::info::{Id, Subject};
use crate::messages::Message;
use crate::modulation_marks;
use crate::parameter_gesture::{self, AutomationState};
use crate::style::detail;
use iced::alignment::Horizontal;
use iced::widget::{Space, container, row, stack};
use iced::{Element, Length, Rectangle, Size, Task};
use qtable_engine::edit::ProjectEdit;
use qtable_engine::model::{
    ArgumentRef, BeatTime, Breakpoint, ColourSize, ControlRef, Device, DeviceId, FieldDef,
    FieldRef, Handle, JointControl, JointKind, LaneNumbers, PALETTE_COLOURS,
};
use std::ops::Range;

/// The pad's part of its first argument's control ids, and a span's.
pub(super) const PAD: &str = "xy";
/// A figure is no narrower than this, so a single digit can be clicked.
const LEAST: f32 = 24.0;

/// The argument under a pad's id, as its first argument's own control would be named.
fn draft(control: ControlId) -> Option<DraftKey> {
    control.action_on(PAD)
}

/// The two arguments of the pad or the span that takes `key`, in order, and which of them it is.
fn axes(app: &App, key: &FaceField) -> Option<([FaceField; 2], usize)> {
    let (_, axes, at) = pair(app, key)?;
    Some((axes, at))
}

/// `axes`, and which control it is that takes them.
pub(super) fn pair(app: &App, key: &FaceField) -> Option<(JointKind, [FaceField; 2], usize)> {
    if !key.parameter {
        return None;
    }
    let (_, surface) = surface(app, key.device)?;
    let fields = &surface
        .parameters()
        .iter()
        .find(|p| p.key == key.entry)?
        .fields;
    let position = fields.iter().position(|field| field.key == key.field)?;
    let (first, joint) = JointControl::taking(fields, position)?;
    if !matches!(joint.kind, JointKind::Xy | JointKind::Span) {
        return None;
    }
    let axis = |at: usize| {
        Some(FaceField {
            field: fields.get(at)?.key.clone(),
            ..key.clone()
        })
    };
    let axes = [axis(first)?, axis(first + 1)?];
    Some((joint.kind, axes, position - first))
}

/// Whether a pad or a span takes the argument, whose number is then a figure on it.
pub(super) fn takes(app: &App, key: &FaceField) -> bool {
    axes(app, key).is_some()
}

/// The pad or the span `control` names, by its first argument.
pub(super) fn of(app: &App, control: ControlId) -> Option<FaceField> {
    let (key, _) = collapsed::face_argument(app, draft(control)?)?;
    takes(app, &key).then_some(key)
}

/// Whether `control` is a pad or a span.
pub(in crate::device_chain) fn is_pad(app: &App, control: ControlId) -> bool {
    of(app, control).is_some()
}

/// A press on a pad or a span selects it, and its first argument in the editor unless the other is there.
pub(crate) fn pressed(app: &mut App, control: ControlId) {
    if let Some(key) = of(app, control) {
        collapsed::choose_joint(app, &key);
    }
}

/// What a hand on the pad of `key` sets, each axis a fraction of its range: one message, and one edit.
pub(super) fn place(app: &mut App, key: FaceField, set: xy_pad::Set, release: bool) {
    // A figure still being typed lands first, as at any click away, and the hand's place over it. One
    // that is refused goes, with its error.
    super::commit_exact(app);
    let Some((axes, _)) = axes(app, &key) else {
        return;
    };
    let mut values: Vec<(FieldRef, f64)> = Vec::new();
    for (axis, part) in axes.iter().zip(set) {
        let (Some(part), Some(spec)) = (part, collapsed::named_spec(app, axis)) else {
            continue;
        };
        let value = if part >= 1.0 {
            spec.max
        } else {
            spec.min + part * (spec.max - spec.min)
        };
        match spec.check(value) {
            Ok(value) => values.extend(collapsed::reference(app, axis).map(|axis| (axis, value))),
            Err(error) => {
                app.status.show_error(error);
                return;
            }
        }
    }
    if parameter_gesture::together(app, &values, release) {
        let target = values[0].0.parameter.clone();
        let values = values
            .into_iter()
            .map(|(axis, value)| (axis.field, value))
            .collect();
        run(app, ProjectEdit::SetParameter { target, values });
    }
    collapsed::choose_joint(app, &key);
}

/// Opens a figure with the character typed at `control`: a pad's X, and of a span the end last pressed.
pub(in crate::device_chain) fn open(
    app: &mut App,
    control: ControlId,
    text: String,
) -> Task<Message> {
    let track = |key: &FaceField| app.project().device(key.device).map(|(track, _)| track.id);
    let key = of(app, control).filter(|key| super::super::shown_track(app) == track(key));
    let Some(key) = key.filter(|_| app.device_chain.face.exact.is_none()) else {
        return Task::none();
    };
    let key = super::span::pressed_end(app, &key).unwrap_or(key);
    let opened = super::update(app, Action::Exact(key, text));
    opened.chain(collapsed::type_on())
}

/// Tab at a figure that is being typed: its number lands, and the pad's other figure takes the
/// keyboard. None where none is.
pub(crate) fn next_figure(app: &mut App) -> Option<Task<Message>> {
    let (key, _) = app.device_chain.face.exact.clone()?;
    let (kind, axes, at) = pair(app, &key)?;
    crate::gesture_steps::isolated(app, |app| collapsed::commit(app, &key));
    if app.device_chain.face.exact.is_some() {
        // Refused: it keeps the keyboard, to be put right, as with Return.
        return Some(Task::none());
    }
    let (_, surface) = surface(app, key.device)?;
    let index = surface
        .parameters()
        .iter()
        .position(|p| p.key == key.entry)?;
    let fields = &surface.parameters()[index].fields;
    let position = fields.iter().position(|f| f.key == axes[1 - at].field)?;
    let other = DraftKey::Surface(key.device, SurfaceField::Face(true, index, position));
    // A pad typed at stays the selected control, so the next digit starts at X again; a figure that
    // was clicked hands the selection on.
    let selected = app.control_focus.current();
    if let (JointKind::Span, Some(selected)) = (kind, selected) {
        // Its figure has a box only while it is selected, and a digit then starts the number there.
        app.control_focus
            .claim(ControlId::field(selected.view(), other));
        return Some(Task::none());
    }
    if let Some(selected) = selected.filter(|id| draft(*id).is_none()) {
        app.control_focus
            .claim(ControlId::field(selected.view(), other));
    }
    Some(iced::widget::operation::focus(other.input_id()))
}

/// A part of a control over several arguments, as Map Mode shows it.
pub(crate) struct Mapped {
    pub control: ControlRef,
    /// What its cell says; a chip's says nothing until it is mapped.
    pub name: &'static str,
    /// Whether it shows a colour a user picked.
    pub over_colour: bool,
}

/// What the controls over several arguments on the shown track have to map: a pad's axes, a span's ends
/// and its slide, and a colour's three parts, its alpha and its chips.
pub(crate) fn parts(app: &App) -> Vec<Mapped> {
    let track = super::super::shown_track(app).and_then(|id| app.project().track(id));
    let mut parts = Vec::new();
    for (track, device) in track
        .iter()
        .flat_map(|t| t.devices.iter().map(move |d| (t, d)))
    {
        let Some(surface) = device.surface_view(&app.project().definitions) else {
            continue;
        };
        for parameter in surface.parameters() {
            let joints = JointControl::all(&parameter.fields);
            for (first, joint) in joints {
                let argument = |at: usize| {
                    let field = &parameter.fields[at].key;
                    collapsed::field_ref(track.id, device.id, &parameter.key, field)
                };
                let mut arguments = joint.positions(first).map(argument);
                match joint.kind {
                    JointKind::Span => {
                        let slide = ControlRef::Handle {
                            control: argument(first),
                            handle: Handle::Slide,
                        };
                        let [low, high] = [first, first + 1].map(argument);
                        let [low, high] = [low, high].map(ControlRef::Argument);
                        let named = [(low, "Low"), (slide, "Slide"), (high, "High")];
                        parts.extend(named.map(|(control, name)| Mapped {
                            control,
                            name,
                            over_colour: false,
                        }));
                    }
                    JointKind::Xy => {
                        let axes = arguments.map(ControlRef::Argument);
                        parts.extend(axes.zip(["X", "Y"]).map(|(control, name)| Mapped {
                            control,
                            name,
                            over_colour: false,
                        }));
                    }
                    JointKind::Colour(colour) => {
                        let names = match colour.size {
                            ColourSize::Swatch => ["H", "S", "B", "A"],
                            ColourSize::Picker => ["Hue", "Saturation", "Brightness", "Alpha"],
                        };
                        let control = argument(first);
                        let handle = |handle| ControlRef::Handle {
                            control: control.clone(),
                            handle,
                        };
                        let alpha = arguments.nth(3).map(ControlRef::Argument);
                        let named = Handle::COLOUR.map(handle).into_iter().chain(alpha);
                        let chips = (0..PALETTE_COLOURS as u8).map(|at| handle(Handle::Chip(at)));
                        let all = named.zip(names).chain(chips.map(|chip| (chip, "")));
                        parts.extend(all.map(|(control, name)| Mapped {
                            control,
                            name,
                            over_colour: true,
                        }));
                    }
                }
            }
        }
    }
    parts
}

/// Escape at a selected pad: a figure that has the keyboard lets go of it.
pub(crate) fn lets_go(app: &App) -> bool {
    app.control_focus
        .current()
        .is_some_and(|id| is_pad(app, id))
}

/// Where a pad or a span stands, for its ids and its Info View.
pub(super) struct Spot {
    pub location: View,
    /// The parameter's place among the Surface's, and the first argument's among the parameter's.
    pub index: usize,
    pub first: usize,
    pub subjects: [Subject; 2],
}

/// The pad `joint` over the arguments `keys`, `area` large.
pub(super) fn view<'a>(
    app: &'a App,
    device: &Device,
    spot: Spot,
    joint: &JointControl,
    keys: [FaceField; 2],
    fields: [&FieldDef; 2],
    area: Size,
) -> Element<'a, Message> {
    let Spot {
        location,
        index,
        first,
        subjects,
    } = spot;
    let inactive = !crate::device_chain::shown_on(app, device);
    let spec = fields.map(FieldDef::spec);
    let part =
        |axis: usize, value: f64| (value - spec[axis].min) / (spec[axis].max - spec[axis].min);
    let value: [f64; 2] = std::array::from_fn(|at| collapsed::shown(app, &keys[at], fields[at]));
    let place = std::array::from_fn(|at| part(at, value[at]));
    let references = keys.each_ref().map(|key| collapsed::reference(app, key));
    let clip = references
        .each_ref()
        .map(|axis| parameter_gesture::clip_value(app, axis.as_ref()?));
    let ring = (clip != [None; 2])
        .then(|| std::array::from_fn(|at| clip[at].map_or(place[at], |value| part(at, value))));
    let pad = XyPad {
        at: place,
        default: std::array::from_fn(|at| part(at, fields[at].default_value())),
        nudge: spec
            .each_ref()
            .map(|spec| Nudge::from_spec(spec).fraction()),
        press: joint.press,
        release: joint.release,
        clip: ring,
        moved: std::array::from_fn(|at| {
            modulation_marks::moves(app, references[at].as_ref(), &spec[at], value[at])
        }),
    };
    let device_id = device.id;
    let named = move |at: usize| {
        let field = SurfaceField::Face(true, index, first + at);
        DraftKey::Surface(device_id, field)
    };
    let id = ControlId::field_action(location, named(0), PAD);
    let drives = [0, 1].map(|at| collapsed::driven(app, &keys[at], fields[at]));
    let set = |release: bool| {
        let key = keys[0].clone();
        move |set| super::view::msg(Action::Place(key.clone(), set, release))
    };
    let controls = app.controls().about(&subjects[0]);
    let pad = Control::new(id, Id::SurfacePad, pad).inactive(inactive);
    let live = !app.map_mode.on;
    let path = path(app, device, &references);
    let figure_id = move |at: usize| ControlId::field(location, named(at));
    // A figure that is selected, or typed, is a number box to the hand. Until then its press is the pad's.
    let exact = app.device_chain.face.exact.as_ref();
    let open = [0, 1].map(|at| {
        app.control_focus.has(figure_id(at)) || exact.is_some_and(|(key, _)| *key == keys[at])
    });
    let places: [Rectangle; 2] = std::array::from_fn(|at| {
        let width = figure_width(app, &keys[at], fields[at], value[at]);
        Rectangle {
            x: [ASIDE, area.width - ASIDE - width][at],
            y: area.height - INSET - xy_pad::FIGURES,
            width,
            height: xy_pad::FIGURES,
        }
    });
    let pad = controls.xy_pad(
        pad,
        area,
        live,
        drives,
        places,
        path,
        std::array::from_fn(|at| (!open[at]).then_some(places[at])),
        set(false),
        set(true),
        move |at| Message::ControlFocused(figure_id(at)),
    );
    let figure = |at: usize, side: Horizontal| {
        let id = figure_id(at);
        let controls = app.controls().about(&subjects[at]);
        let figure = figure(
            app, controls, id, &keys[at], fields[at], value[at], inactive, side,
        );
        PassThrough::new(figure, live && !open[at])
    };
    let figures = row![
        figure(0, Horizontal::Left),
        Space::new().width(Length::Fill),
        figure(1, Horizontal::Right),
    ];
    let figures = container(figures)
        .width(area.width)
        .height(area.height)
        .padding([INSET, ASIDE])
        .align_y(iced::alignment::Vertical::Bottom);
    let references: Vec<_> = references.into_iter().flatten().collect();
    // The first click of two is the pad's and the second its number box's, so neither would count both.
    let resets = keys
        .each_ref()
        .map(|key| super::view::msg(Action::Reset(key.clone())));
    let parts = places.into_iter().zip(resets).filter(|_| live).collect();
    let widget = on_double_click_in(stack![pad, figures], parts);
    parameter_gesture::menu_over(app, Default::default(), widget, &references, &subjects[0])
}

/// The path the playing clip takes over the pad of these two axes, and whether something has taken either
/// of them from it. None where no clip drives them by one lane.
fn path<'a>(
    app: &'a App,
    device: &Device,
    axes: &[Option<FieldRef>; 2],
) -> Option<(Course<'a>, bool)> {
    let [Some(x), Some(y)] = axes else {
        return None;
    };
    let arguments = [x.clone(), y.clone()];
    let (held, points, over) = playing_lane(app, device.id, &arguments)?;
    let states = arguments.map(|axis| parameter_gesture::automation_state(app, &axis));
    let course = Course::new(&held.numbers, points, over, None);
    Some((course, states.iter().any(|state| state.overridden())))
}

/// The one lane by which the playing clip drives the control of these `arguments`: what its points hold,
/// the points, and the stretch of time that plays. None where no clip drives them so.
pub(super) fn playing_lane<'a>(
    app: &'a App,
    device: DeviceId,
    arguments: &[FieldRef],
) -> Option<(LaneNumbers, &'a [Breakpoint], Range<BeatTime>)> {
    let state = |argument| parameter_gesture::automation_state(app, argument);
    if arguments
        .iter()
        .map(state)
        .any(|state| state == AutomationState::None)
    {
        return None;
    }
    let first = arguments.first()?;
    let (track, _) = app.project().device(device)?;
    let playing = app.snapshot.tracks.iter().find(|t| t.id == track.id)?;
    let clip = track.slots.get(playing.playing_slot?)?.clip.as_ref()?;
    let target = ArgumentRef {
        device: first.parameter.device,
        parameter: first.parameter.key.clone(),
        field: first.field.clone(),
    };
    let mut lanes = clip.lanes.iter().filter_map(|lane| lane.envelope());
    let lane = lanes.find(|lane| lane.target == target)?;
    let held = track
        .lane_numbers(&app.project().definitions, &target)
        .ok()?;
    held.kind?;
    let region = lane.region.unwrap_or_else(|| clip.region()).normalised();
    let over = if region.looping {
        region.start.min(region.loop_start)..region.loop_end
    } else {
        region.start..region.end
    };
    Some((held, &lane.points, over))
}

/// Between the pad's foot and its figures. At the sides they leave the handle its corner, where a press
/// is the pad's.
const INSET: f32 = 2.0;
const ASIDE: f32 = 2.0 * xy_pad::MARGIN;

/// The width of the box `figure` makes: as wide as it goes while it is typed in.
pub(super) fn figure_width(app: &App, key: &FaceField, field: &FieldDef, value: f64) -> f32 {
    let most = (detail::DEVICE_CONTROL_WIDTH - 2.0 * ASIDE - detail::LABEL_GAP) / 2.0;
    let mut exact = app.device_chain.face.exact.iter();
    if exact.any(|(typed, _)| typed == key) {
        return most;
    }
    let face = Face::canvas(detail::COMPACT_TEXT_SIZE as f32);
    let room = measure::width_kept(&collapsed::display(field, value), face);
    (room + 2.0 * FIGURE_PADDING)
        .ceil()
        .max(LEAST - 1.0)
        .min(most - 1.0)
        + 1.0
}

/// One axis's number on the pad, or one end's on a span: a number box that shows only its figure until
/// it is selected.
#[allow(clippy::too_many_arguments)]
pub(super) fn figure<'a>(
    app: &'a App,
    controls: crate::drafts::Controls<'_>,
    id: ControlId,
    key: &FaceField,
    field: &FieldDef,
    value: f64,
    inactive: bool,
    side: Horizontal,
) -> Element<'a, Message> {
    let exact = app.device_chain.face.exact.as_ref();
    let typed = exact.filter(|(typed, _)| typed == key);
    let stored = collapsed::display(field, value);
    let text = typed.map_or(stored.as_str(), |(_, text)| text);
    let width = figure_width(app, key, field, value);
    let number = Control::new(id, Id::SurfaceNumber, Number::new("").on_picture(side))
        .nudge(Nudge::from_spec(&field.spec()))
        .role(SizeRole::Fixed {
            width,
            height: xy_pad::FIGURES,
        })
        .inactive(inactive)
        .invalid(typed.is_some() && app.device_chain.face.error)
        .input_id(typed.map(|_| collapsed::exact_input()));
    let input = {
        let key = key.clone();
        move |text| super::view::msg(Action::Exact(key.clone(), text))
    };
    let submit = super::view::msg(Action::CommitExact(key.clone()));
    let reset = super::view::msg(Action::Reset(key.clone()));
    controls.number(number, text, input, submit, Some(reset))
}

#[cfg(test)]
#[path = "xy_tests.rs"]
pub(super) mod tests;
