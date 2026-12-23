//! The Particles face: four cells (Points, Space, Motion and View), and, expanded, the editor
//! beside it. The Motion cell shows the chosen mode's parameters as a page, its chooser in the
//! cell's title strip; the View cell holds the display and the stream's health counts.
use super::layout::{self, Body, Cell, Row};
use super::{Action, display, editor, msg, reference};
use crate::app::App;
use crate::control::help::Help;
use crate::control::{self, Dropdown, Number, SizeRole, State, Toggle, device_layout};
use crate::control_focus::View;
use crate::device_chain::typed_value;
use crate::drafts::{Control, ControlId, DraftKey, ParticlesField};
use crate::info::{EntryRef, Id, Subject};
use crate::messages::Message;
use crate::parameter_gesture;
use crate::style::detail;
use iced::widget::{Space, column, container, row};
use iced::{Element, Length};
use qtable_engine::model::ParticleMotion;
use qtable_engine::model::{
    ControlRef, Device, DeviceId, EntryKey, FieldKey, ParticleParameter as P, ParticlesDevice,
    TrackId,
};

/// The device's width in the chain: the face, and expanded, a divider and the editor.
pub(in crate::device_chain) fn width(device: &Device) -> f32 {
    if device.expanded {
        layout::face_width() + 1.0 + editor::WIDTH
    } else {
        layout::face_width()
    }
}

pub(in crate::device_chain) fn view<'a>(
    app: &'a App,
    device: &'a Device,
    location: View,
) -> Element<'a, Message> {
    let Some((track, particles)) = super::particles_of(app, device.id) else {
        return Space::new().into();
    };
    let face = face(app, device, particles, track, location);
    if !device.expanded {
        return face;
    }
    row![
        container(face).width(layout::face_width()),
        crate::control::rule::rule(
            &app.theme,
            crate::control::rule::Axis::Vertical,
            crate::control::rule::Level::Deep
        ),
        editor::view(app, device, particles, track, location),
    ]
    .into()
}

fn face<'a>(
    app: &'a App,
    device: &'a Device,
    particles: &'a ParticlesDevice,
    track: TrackId,
    location: View,
) -> Element<'a, Message> {
    // The page follows what the chooser shows, so an envelope on Motion moves both.
    let motion = ParticleMotion::from_value(
        parameter_gesture::shown_value(app, &reference(track, device.id, P::Motion))
            .unwrap_or(particles.values.motion),
    );
    let mut columns = row![].spacing(detail::CONTROL_GAP);
    for cells in layout::COLUMNS {
        let mut stack = column![]
            .spacing(detail::CONTROL_GAP)
            .width(detail::DEVICE_CELL_WIDTH)
            .height(Length::Fill);
        for cell in *cells {
            stack = stack.push(cell_view(
                app, device, particles, track, location, cell, motion,
            ));
        }
        columns = columns.push(stack);
    }
    container(columns)
        .padding(detail::DEVICE_BODY_INSET)
        .height(Length::Fill)
        .into()
}

/// One cell, as tall as the body. The Motion cell's strip carries its chooser and the View cell's
/// the state word; neither changes the cell's size.
fn cell_view<'a>(
    app: &'a App,
    device: &'a Device,
    particles: &'a ParticlesDevice,
    track: TrackId,
    location: View,
    cell: &Cell,
    motion: ParticleMotion,
) -> Element<'a, Message> {
    let title = device_layout::title_text(app.theme, cell.title.to_owned(), device.active)
        .wrapping(iced::widget::text::Wrapping::None);
    let rows = |rows: &'static [Row], under: &str| {
        rows_view(app, device, particles, track, location, rows, under)
    };
    let (strip, body): (Element<'a, Message>, Element<'a, Message>) = match cell.body {
        Body::Rows(page) => (title.into(), rows(page, cell.title)),
        Body::Pages { chooser, .. } => (
            row![
                title,
                Space::new().width(Length::Fill),
                parameter_view(
                    app,
                    device,
                    particles,
                    track,
                    location,
                    chooser,
                    cell.title,
                    Place::Strip,
                ),
                Space::new().width(detail::DEVICE_CELL_PADDING),
            ]
            .align_y(iced::Alignment::Center)
            .into(),
            rows(cell.body.rows(motion), layout::page_title(cell, motion)),
        ),
        Body::View => {
            let standing = display::standing(app, device, particles, track);
            let word = display::state_word(standing);
            (
                row![
                    title,
                    Space::new().width(Length::Fill),
                    device_layout::title_text(app.theme, word.to_owned(), device.active)
                        .wrapping(iced::widget::text::Wrapping::None)
                        .info(Id::ParticlesState, Message::Info),
                    Space::new().width(detail::DEVICE_CELL_PADDING),
                ]
                .align_y(iced::Alignment::Center)
                .into(),
                display::body(app, device, particles, track, motion, standing),
            )
        }
    };
    device_layout::cell_with(
        app.theme,
        strip,
        detail::DEVICE_CELL_WIDTH,
        Length::Fill,
        Some(body),
        false,
    )
}

/// Rows of parameters 2 px apart, each named under `title` ("Orbit Radius" under Orbit reads
/// "Radius"). A pair shares its row as two halves; where one half has a label row and the other
/// none (Count and Clear), the unlabelled one drops to the field line.
pub(super) fn rows_view<'a>(
    app: &'a App,
    device: &'a Device,
    particles: &'a ParticlesDevice,
    track: TrackId,
    location: View,
    rows: &[Row],
    title: &str,
) -> Element<'a, Message> {
    let mut body = column![].spacing(detail::DEVICE_ROW_GAP);
    for row_of in rows {
        let draw = |parameter: P, place: Place| {
            parameter_view(
                app, device, particles, track, location, parameter, title, place,
            )
        };
        body = body.push(match *row_of {
            Row::One(parameter) => draw(parameter, Place::Full),
            Row::Pair(a, b) => {
                let level = |parameter: P, other: P| -> Element<'a, Message> {
                    let control = draw(parameter, Place::Half);
                    if layout::has_label_row(other) && !layout::has_label_row(parameter) {
                        column![
                            Space::new().height(detail::DEVICE_LABEL_ROW + detail::LABEL_GAP),
                            control
                        ]
                        .into()
                    } else {
                        control
                    }
                };
                row![level(a, b), level(b, a)]
                    .spacing(detail::CONTROL_GAP)
                    .into()
            }
        });
    }
    body.into()
}

/// The parameter's name inside a cell titled for its group: "Drift Speed" in Drift reads "Speed".
pub(super) fn short_name(parameter: P, cell: &str) -> String {
    let spec = parameter.spec(&qtable_engine::model::ParticleBounds::default());
    let name = spec.name.as_ref();
    name.strip_prefix(cell)
        .and_then(|rest| rest.strip_prefix(' '))
        .unwrap_or(name)
        .to_owned()
}

#[derive(Clone, PartialEq)]
struct Choice(usize, String);
impl std::fmt::Display for Choice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.1)
    }
}

/// Where a parameter's control sits, which sets its size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Place {
    /// A row of its own: a number box is half the row, the rest fill it.
    Full,
    /// One half of a row shared with another.
    Half,
    /// A cell's title strip: a fixed width and the strip's control height, no label row.
    Strip,
}

impl Place {
    /// The control's width and height.
    pub(super) fn size(self, parameter: P) -> (f32, f32) {
        match self {
            Self::Strip => (
                detail::PARTICLES_CHOOSER_WIDTH,
                detail::DEVICE_STRIP_CONTROL_HEIGHT,
            ),
            Self::Half => (detail::DEVICE_NUMBER_WIDTH, detail::CONTROL_HEIGHT),
            Self::Full if parameter.control() == qtable_engine::model::Control::NumberBox => {
                (detail::DEVICE_NUMBER_WIDTH, detail::CONTROL_HEIGHT)
            }
            Self::Full => (detail::DEVICE_CONTROL_WIDTH, detail::CONTROL_HEIGHT),
        }
    }
}

/// One parameter's control in its place: numbers and enums under a label row (an enum in a title
/// strip has none), a slider or toggle carrying its own label. Each keeps its automation marks,
/// mapping and context menu wherever it sits.
#[allow(clippy::too_many_arguments)]
pub(super) fn parameter_view<'a>(
    app: &'a App,
    device: &'a Device,
    particles: &'a ParticlesDevice,
    track: TrackId,
    location: View,
    parameter: P,
    cell: &str,
    place: Place,
) -> Element<'a, Message> {
    let id: DeviceId = device.id;
    let spec = parameter.spec(&particles.settings.bounds);
    let field = reference(track, id, parameter);
    let stored = particles.values.get(parameter);
    let value = parameter_gesture::shown_value(app, &field).unwrap_or(stored);
    let key = DraftKey::Particles(id, ParticlesField::Parameter(parameter));
    let control_id = ControlId::field(location, key);
    let inactive = !device.active;
    let label = short_name(parameter, cell);
    let subject = Subject::SurfaceField(
        EntryRef::surface(true, track, id, &EntryKey(parameter.key().into())),
        FieldKey(super::VALUE.into()),
    );
    let controls = app.controls().about(&subject);
    let drives = Some(ControlRef::Argument(field));
    let labelled = layout::has_label_row(parameter) && place != Place::Strip;
    let (width, height) = place.size(parameter);
    let publish =
        move |value: f64, release: bool| msg(Action::Value(id, parameter, value, release));
    let typed = app.drafts.values.get(&key);
    // Typing at a slider draws a number box over its number until the value lands.
    let typed_over = typed.is_some() && super::typed_over(parameter);
    let control = if typed_over {
        qtable_engine::model::Control::NumberBox
    } else {
        parameter.control()
    };
    let widget: Element<'a, Message> = match control {
        qtable_engine::model::Control::NumberBox => {
            let text = typed.cloned().unwrap_or_else(|| spec.format(value));
            let number = Control::new(control_id, Id::ParticlesNumber, Number::new(""))
                .drives_when(drives)
                .nudge(control::Nudge::from_spec(&spec))
                .role(if typed_over {
                    typed_value::field_role(false)
                } else {
                    SizeRole::Fill
                })
                .inactive(inactive)
                .invalid(app.drafts.errors.contains_key(&key));
            let input = controls.number(
                number,
                &text,
                move |s| msg(Action::Draft(key, s)),
                msg(Action::Submit(key)),
                Some(publish(spec.default, true)),
            );
            if typed_over {
                let behind = control::Slider {
                    fraction: (value - spec.min) / (spec.max - spec.min).max(f64::MIN_POSITIVE),
                    label: String::new(),
                };
                let behind =
                    Control::new(control_id, Id::ParticlesNumber, behind).inactive(inactive);
                typed_value::over_slider(controls, behind, label.clone(), input)
            } else {
                input
            }
        }
        qtable_engine::model::Control::Toggle => controls.toggle(
            Control::new(
                control_id,
                Id::ParticlesToggle,
                Toggle {
                    label: label.clone(),
                },
            )
            .drives_when(drives)
            .role(SizeRole::Fill)
            .inactive(inactive)
            .lit(value != 0.0),
            publish(if value == 0.0 { 1.0 } else { 0.0 }, true),
        ),
        qtable_engine::model::Control::Enum => {
            let options: Vec<Choice> = parameter
                .options()
                .iter()
                .enumerate()
                .map(|(index, option)| Choice(index, option.label.clone()))
                .collect();
            let selected = options.get(value.round().max(0.0) as usize).cloned();
            controls.dropdown(
                Control::new(control_id, Id::ParticlesEnum, Dropdown)
                    .drives_when(drives)
                    .role(if place == Place::Strip {
                        SizeRole::Fixed { width, height }
                    } else {
                        SizeRole::Fill
                    })
                    .inactive(inactive),
                options,
                selected,
                move |option| publish(option.0 as f64, true),
            )
        }
        qtable_engine::model::Control::Slider | qtable_engine::model::Control::Dial => {
            let span = (spec.max - spec.min).max(f64::MIN_POSITIVE);
            let shown = spec.format(value);
            controls.slider(
                Control::new(
                    control_id,
                    Id::ParticlesValue,
                    control::Slider {
                        fraction: (value - spec.min) / span,
                        label: format!("{label} {shown}"),
                    },
                )
                .drives_when(drives)
                .inactive(inactive)
                .default_to((spec.default - spec.min) / span)
                .nudge(control::Nudge::from_spec(&spec).fraction()),
                move |fraction| publish(spec.min + fraction * span, false),
                move |fraction| publish(spec.min + fraction * span, true),
            )
        }
        qtable_engine::model::Control::Text => Space::new().into(),
    };
    let widget = parameter_gesture::menu(
        app,
        container(widget).width(width).height(height).into(),
        &subject,
    );
    if labelled {
        container(device_layout::labelled(
            controls,
            label,
            State::default(),
            widget,
        ))
        .width(width)
        .into()
    } else {
        container(widget).width(width).into()
    }
}
