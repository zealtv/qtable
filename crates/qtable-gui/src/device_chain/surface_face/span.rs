//! The span of a parameter: one control over a low and a high, two neighbouring arguments that share a
//! range. A hand on an end sets that argument alone; one on the bar between them sets both in one
//! message and keeps the width. What it shares with the pad, how a figure is typed and how Tab goes on
//! to the other, is `xy`'s.
use super::collapsed::{self, FaceField};
use super::xy::{self, PAD, Spot};
use super::{Action, run};
use crate::app::App;
use crate::control::corner::Place;
use crate::control::double_click::on_double_click_in;
use crate::control::span::{Figure, Grip, Set};
use crate::control::{Nudge, Span};
use crate::drafts::{Control, ControlId, DraftKey, SurfaceField};
use crate::info::Id;
use crate::messages::Message;
use crate::modulation_marks;
use crate::parameter_gesture::{self, AutomationState};
use iced::alignment::Horizontal;
use iced::widget::{container, stack};
use iced::{Element, Rectangle, Size};
use qtable_engine::edit::ProjectEdit;
use qtable_engine::model::{ControlRef, Device, FieldDef, FieldRef, Handle, JointKind, Window};

/// A press on a span took the argument `end`, or both, and then low stands for them.
pub(super) fn take(app: &mut App, end: FaceField) {
    collapsed::choose_argument(app, &end);
    app.device_chain.face.end = Some(end);
}

/// The end of the span at `key` last pressed. None where another control stands there.
pub(super) fn pressed_end(app: &App, key: &FaceField) -> Option<FaceField> {
    let (JointKind::Span, ends, _) = xy::pair(app, key)? else {
        return None;
    };
    let pressed = app.device_chain.face.end.as_ref();
    let pressed = pressed.filter(|end| ends.contains(end));
    Some(pressed.unwrap_or(&ends[0]).clone())
}

/// What a hand on the span at `key` sets: one message, and one edit.
pub(super) fn play(app: &mut App, key: FaceField, set: Set, release: bool) {
    // A figure still being typed lands first, as at any click away.
    super::commit_exact(app);
    let Some((JointKind::Span, ends, _)) = xy::pair(app, &key) else {
        return;
    };
    let Some(spec) = collapsed::named_spec(app, &ends[0]) else {
        return;
    };
    let range = [spec.min, spec.max];
    let reach = spec.max - spec.min;
    let at = |part: f64| {
        if part >= 1.0 {
            spec.max
        } else {
            spec.min + part * reach
        }
    };
    let numbers = match set {
        Set::Low(low) => [Some(at(low)), None],
        Set::High(high) => [None, Some(at(high))],
        Set::Slide { low, width } => {
            // The width is held as a number, so that two whole numbers keep it too.
            let width = spec.check(spec.min + width * reach);
            let from = spec.check(at(low));
            let (Ok(width), Ok(low)) = (width, from) else {
                return;
            };
            let window = Window {
                ends: [low, low + (width - spec.min)],
                range,
            };
            window.from_low(low).map(Some)
        }
        Set::Home => ends
            .each_ref()
            .map(|end| Some(collapsed::fields(app, end)?.default_value())),
    };
    let mut values: Vec<(FieldRef, f64)> = Vec::new();
    for (end, number) in ends.iter().zip(numbers) {
        let Some(number) = number else {
            continue;
        };
        match spec.check(number) {
            Ok(value) => values.extend(collapsed::reference(app, end).map(|end| (end, value))),
            Err(error) => {
                app.status.show_error(error);
                return;
            }
        }
    }
    if parameter_gesture::together(app, &values, release) {
        let target = values[0].0.parameter.clone();
        let values = values.into_iter().map(|(end, value)| (end.field, value));
        let values = values.collect();
        run(app, ProjectEdit::SetParameter { target, values });
    }
}

/// Where the clip has the two `ends` while something holds either of them, and `value` is in force. In
/// order as what is sent is: an end the clip moves stops at one that no clip does, and where it moves
/// both, the lower is low. None where nothing holds an end from a clip that goes on.
fn clips_band(app: &App, ends: &[Option<FieldRef>; 2], value: [f64; 2]) -> Option<[f64; 2]> {
    let clip = ends
        .each_ref()
        .map(|end| parameter_gesture::clip_value(app, end.as_ref()?));
    if clip == [None; 2] {
        return None;
    }
    let moved = |at: usize| {
        let state = |end| parameter_gesture::automation_state(app, end);
        clip[at].is_some() || ends[at].as_ref().map(state) == Some(AutomationState::Following)
    };
    let mut band = std::array::from_fn(|at| clip[at].unwrap_or(value[at]));
    JointKind::Span.order(&mut band, |at| (!moved(at)).into());
    Some(band)
}

/// The span over the arguments `keys`, `area` large.
pub(super) fn view<'a>(
    app: &'a App,
    device: &Device,
    spot: Spot,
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
    let spec = fields[0].spec();
    let part = |value: f64| ((value - spec.min) / (spec.max - spec.min)).clamp(0.0, 1.0);
    let value: [f64; 2] = std::array::from_fn(|at| collapsed::shown(app, &keys[at], fields[at]));
    let references = keys.each_ref().map(|key| collapsed::reference(app, key));
    let clip = clips_band(app, &references, value).map(|band| band.map(part));
    let device = device.id;
    let named = move |at: usize| {
        let field = SurfaceField::Face(true, index, first + at);
        DraftKey::Surface(device, field)
    };
    let figure_id = move |at: usize| ControlId::field(location, named(at));
    // A figure that is selected, or typed, has a number box over it.
    let exact = app.device_chain.face.exact.as_ref();
    let typed = |at: usize| exact.filter(|(key, _)| *key == keys[at]);
    let open = [0, 1].map(|at| typed(at).is_some() || app.control_focus.has(figure_id(at)));
    let live = !app.map_mode.on;
    let span = Span {
        ends: value.map(part),
        nudge: Nudge::from_spec(&spec).fraction(),
        clip,
        figures: std::array::from_fn(|at| collapsed::display(fields[at], value[at])),
        drawn: open.map(|open| live && !open),
        room: crate::control::span::figure_room(fields[0]),
        moved: std::array::from_fn(|at| {
            modulation_marks::moves(app, references[at].as_ref(), &spec, value[at])
        }),
    };
    let places = span.figure_places(Rectangle::with_size(area));
    let id = ControlId::field_action(location, named(0), PAD);
    let [low, high] = [0, 1].map(|at| collapsed::driven(app, &keys[at], fields[at]));
    let slide = references[0].clone().map(|control| ControlRef::Handle {
        control,
        handle: Handle::Slide,
    });
    let set = |release: bool| {
        let key = keys[0].clone();
        move |set| super::view::msg(Action::Span(key.clone(), set, release))
    };
    let taken = {
        let keys = keys.clone();
        move |grip| {
            let end = usize::from(grip == Grip::High);
            super::view::msg(Action::TakeEnd(keys[end].clone()))
        }
    };
    let control = Control::new(id, Id::SurfaceSpan, span).inactive(inactive);
    let widget = app.controls().about(&subjects[0]).span(
        control,
        area,
        live,
        [low, slide, high],
        places.map(|figure| figure.area),
        set(false),
        set(true),
        taken,
        move |at| Message::ControlFocused(figure_id(at)),
    );
    let mut layers = stack![widget];
    let mut parts = places.map(|figure| figure.area);
    let mut corner = Place::default();
    let sine = corner.hit(Rectangle::with_size(area));
    if live && open != [false; 2] {
        // A layer for each end, open or not: a box in the other's layer would take its text cursor.
        for at in [0, 1] {
            if !open[at] {
                layers = layers.push(iced::widget::Space::new());
                continue;
            }
            let Figure { area: place, side } = places[at];
            let controls = app.controls().about(&subjects[at]);
            let (key, field) = (&keys[at], fields[at]);
            let id = figure_id(at);
            let figure = xy::figure(app, controls, id, key, field, value[at], inactive, side);
            // A box that is typed in may be wider than the figure: it grows away from its end, and
            // stays on the control.
            let width = xy::figure_width(app, key, field, value[at]);
            let x = match side {
                Horizontal::Right => place.x + place.width - width,
                _ => place.x,
            };
            let x = x.min(area.width - width).max(0.0);
            parts[at] = Rectangle { x, width, ..place };
            corner.typing |= typed(at).is_some() && parts[at].intersects(&sine);
            layers = layers.push(
                container(figure)
                    .width(area.width)
                    .height(area.height)
                    .padding(iced::Padding::ZERO.left(x))
                    .align_y(iced::alignment::Vertical::Center),
            );
        }
    }
    let references: Vec<_> = references.into_iter().flatten().collect();
    // A click on a figure puts its number box under the pointer, which would count its own presses from there.
    let resets = keys.map(|key| super::view::msg(Action::Reset(key)));
    let parts = parts.into_iter().zip(resets).filter(|_| live).collect();
    let widget = on_double_click_in(layers, parts);
    parameter_gesture::menu_over(app, corner, widget, &references, &subjects[0])
}

#[cfg(test)]
#[path = "span_tests.rs"]
mod tests;
