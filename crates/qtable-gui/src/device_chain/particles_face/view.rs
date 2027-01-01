//! The Particles face: the picture, and beside it the columns Space, Points and Motion over the foot line,
//! each thing at its place in the table (`layout`). Open, the editor stands left of it, and the face doesn't change.
use super::layout::{self, Draw, Part};
use super::{Action, display, editor, msg, reference};
use crate::app::App;
use crate::control::corner;
use crate::control::points_display::Handle;
use crate::control::rule::{Axis, Level, rule_sized};
use crate::control::toggle_key::NamedKey;
use crate::control::{self, Dropdown, Number, OptionList, SizeRole, State, device_layout, dial};
use crate::control_focus::{Brackets, View};
use crate::device_chain::placed::Placed;
use crate::device_chain::typed_value;
use crate::drafts::{Control, ControlId, DraftKey, ParticlesField};
use crate::info::{EntryRef, Id, Subject};
use crate::messages::Message;
use crate::modulation_marks;
use crate::parameter_gesture;
use crate::style::detail;
use iced::alignment::{Horizontal, Vertical};
use iced::widget::{Space, container, row, text};
use iced::{Element, Size};
use qtable_engine::model::{
    ControlRef, Device, EntryKey, FieldKey, ParticleParameter as P, ParticlesDevice, TrackId,
};

/// The device's width in the chain: the face, and the editor while it is open.
pub(in crate::device_chain) fn width(device: &Device) -> f32 {
    if device.expanded {
        editor::WIDTH + layout::WIDTH
    } else {
        layout::WIDTH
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
    let shown = Shown {
        app,
        device,
        particles,
        track,
        location,
    };
    let face = shown.face();
    if !device.expanded {
        return face;
    }
    row![editor::view(shown), face].into()
}

/// Step keys stand on both sides of the same number.
const STEP_NAMES: [&str; 2] = ["count-down", "count-up"];

#[derive(Clone, PartialEq)]
struct Choice(usize, String);
impl std::fmt::Display for Choice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.1)
    }
}

/// The device a face shows, and where.
#[derive(Clone, Copy)]
pub(super) struct Shown<'a> {
    pub(super) app: &'a App,
    pub(super) device: &'a Device,
    pub(super) particles: &'a ParticlesDevice,
    pub(super) track: TrackId,
    pub(super) location: View,
}

impl<'a> Shown<'a> {
    fn face(self) -> Element<'a, Message> {
        let Self {
            app,
            device,
            particles,
            track,
            location,
        } = self;
        // The columns follow what the tabs show, so an envelope on Motion moves both.
        let motion = super::shown_motion(app, track, device.id, particles);
        let standing = display::standing(app, device, particles, track);
        let mut face = Placed::new(layout::BODY);
        let picture = display::body(app, device, particles, track, motion, standing);
        face.push(layout::PICTURE, picture);
        for (heading, place) in layout::HEADINGS {
            face.push(
                place,
                device_layout::heading(app.theme, heading, place.width),
            );
        }
        let say = layout::say(motion);
        face.push(layout::SAY, self.words(say, layout::SAY, Horizontal::Left));
        let rule = rule_sized(&app.theme, Axis::Horizontal, Level::Group, 1.0);
        face.push(layout::SPACE_RULE, rule);
        let held = (app.device_chain.particles.held)
            .filter(|(held, _)| *held == device.id && crate::gesture_steps::pointer_down(app));
        let held: Vec<P> = held.map_or(Vec::new(), |(_, handle)| {
            let [x, y, radius] = super::points::guided(motion);
            match handle {
                Handle::Centre => vec![x, y],
                Handle::Ring => vec![radius],
            }
        });
        for part in layout::parts(motion) {
            let Part {
                parameter,
                name,
                label,
                place,
            } = part;
            if let Some((place, side)) = label {
                face.push(place, self.words(name, place, side));
            }
            face.push(place, self.control(parameter, name, place.size()));
            if parameter == P::Count {
                for (up, place) in [false, true].into_iter().zip(layout::STEPS) {
                    face.push(place, self.step(up, place.size()));
                }
            }
        }
        let foot = super::foot::view(app, device, particles, track, location, standing);
        face.push(layout::FOOT, foot);
        // Last, since a child keeps its state by its place among them. Round the control, clear of its frame.
        for part in layout::parts(motion) {
            if held.contains(&part.parameter) {
                face.push(part.place.expand(2.0), Element::new(Brackets(app.theme)));
            }
        }
        face.into()
    }

    /// Words on one line in `place`, cut at its edge.
    pub(super) fn words(
        &self,
        words: impl text::IntoFragment<'a>,
        place: iced::Rectangle,
        side: Horizontal,
    ) -> Element<'a, Message> {
        let words = self.app.controls().readout(words, State::default());
        // Beside a field, on the baseline of what the field reads.
        let beside = place.height == detail::CONTROL_HEIGHT;
        container(words.wrapping(text::Wrapping::None))
            .padding(iced::Padding::ZERO.bottom(if beside { 1.0 } else { 0.0 }))
            .width(place.width)
            .height(place.height)
            .align_x(side)
            .align_y(Vertical::Center)
            .clip(true)
            .into()
    }

    /// The value the control of `parameter` shows: an envelope's while one plays.
    pub(super) fn value(&self, parameter: P) -> f64 {
        super::shown(
            self.app,
            self.track,
            self.device.id,
            self.particles,
            parameter,
        )
    }

    fn key(&self, parameter: P) -> DraftKey {
        DraftKey::Particles(self.device.id, ParticlesField::Parameter(parameter))
    }

    fn subject(&self, parameter: P) -> Subject {
        let entry = EntryKey(parameter.key().into());
        Subject::SurfaceField(
            EntryRef::surface(true, self.track, self.device.id, &entry),
            FieldKey(super::VALUE.into()),
        )
    }

    /// The key that takes Count one down or up.
    fn step(&self, up: bool, size: Size) -> Element<'a, Message> {
        let app = self.app;
        let spec = P::Count.spec(&self.particles.settings.bounds);
        let now = self.value(P::Count);
        let next = control::Nudge::from_spec(&spec).next(now, up, false);
        let key = self.key(P::Count);
        let id = ControlId::field_action(self.location, key, STEP_NAMES[usize::from(up)]);
        let step = Control::new(id, Id::ParticlesStep, control::StepKey { up })
            .enabled(next != now)
            .inactive(!self.device.active)
            .role(fixed(size));
        let number = ControlId::field(self.location, key);
        let pressed = msg(Action::Step(self.device.id, number, up));
        app.controls()
            .about(&self.subject(P::Count))
            .step_key(step, (!app.map_mode.on).then_some(pressed))
    }

    /// One parameter's control, `size` large, as the face draws it. It keeps its automation marks,
    /// mapping and context menu wherever it stands.
    pub(super) fn control(
        &self,
        parameter: P,
        name: &'static str,
        size: Size,
    ) -> Element<'a, Message> {
        let app = self.app;
        let id = self.device.id;
        let spec = parameter.spec(&self.particles.settings.bounds);
        let (min, max, default) = (spec.min, spec.max, spec.default);
        let span = (max - min).max(f64::MIN_POSITIVE);
        let value = self.value(parameter);
        let fraction = (value - min) / span;
        let key = self.key(parameter);
        let control_id = ControlId::field(self.location, key);
        let inactive = !self.device.active;
        let subject = self.subject(parameter);
        let controls = app.controls().about(&subject);
        let target = reference(self.track, id, parameter);
        let moved = modulation_marks::moves(app, Some(&target), &spec, value);
        let drives = Some(ControlRef::Argument(target));
        let publish =
            move |value: f64, release: bool| msg(Action::Value(id, parameter, value, release));
        let nudge = control::Nudge::from_spec(&spec);
        let typed = app.drafts.values.get(&key);
        let text = |typed: Option<&String>| typed.cloned().unwrap_or_else(|| spec.format(value));
        let draw = layout::draw(parameter);
        let number = |role: SizeRole| {
            let mut number = Number::new("");
            number.around = layout::around(parameter);
            number.dim = parameter == P::Count && self.value(P::Clear) != 0.0;
            number.moved = moved.filter(|_| draw == Draw::Number);
            let number = Control::new(control_id, Id::ParticlesNumber, number)
                .drives_when(drives.clone())
                .nudge(nudge)
                .role(role)
                .inactive(inactive)
                .invalid(app.drafts.errors.contains_key(&key));
            controls.number(
                number,
                &text(typed),
                move |s| msg(Action::Draft(key, s)),
                msg(Action::Submit(key)),
                Some(publish(default, true)),
            )
        };
        let drag = move |fraction: f64| publish(min + fraction * span, false);
        let release = move |fraction: f64| publish(min + fraction * span, true);
        let start = (default - min) / span;
        let form = match draw {
            Draw::SmallDial => dial::Form::Beside,
            _ => dial::Form::Under,
        };
        // Typing at a slider or dial draws a number box over its number until the value lands; the
        // control behind draws none.
        let shown = if typed.is_some() {
            String::new()
        } else {
            spec.format(value)
        };
        let widget: Element<'a, Message> = match draw {
            Draw::Number => number(SizeRole::Fill),
            Draw::Slider => {
                let slider = control::Slider {
                    fraction,
                    label: shown,
                    name: if typed.is_some() {
                        String::new()
                    } else {
                        name.to_owned()
                    },
                    moved,
                };
                let slider =
                    Control::new(control_id, Id::ParticlesValue, slider).inactive(inactive);
                if typed.is_some() {
                    let input = number(typed_value::slider_role(size));
                    typed_value::over_slider(controls, slider, size, name.to_owned(), input)
                } else {
                    let slider = slider
                        .role(fixed(size))
                        .drives_when(drives.clone())
                        .default_to(start)
                        .nudge(nudge.fraction());
                    controls.slider(slider, drag, release)
                }
            }
            Draw::Dial | Draw::SmallDial => {
                let knob = control::Dial {
                    fraction,
                    value: shown,
                    form,
                    dashed: layout::only_starts(parameter),
                    moved,
                };
                let knob = Control::new(control_id, Id::ParticlesValue, knob).inactive(inactive);
                if typed.is_some() {
                    let input = number(typed_value::dial_role(size, form));
                    typed_value::over_dial(controls, knob, size, input)
                } else {
                    let knob = knob
                        .role(fixed(size))
                        .drives_when(drives.clone())
                        .default_to(start)
                        .nudge(nudge.fraction());
                    controls.dial(knob, drag, release)
                }
            }
            Draw::Tabs => {
                let options = parameter.options().iter();
                let tabs = OptionList {
                    options: options.map(|o| (o.label.clone(), None)).collect(),
                    chosen: value.round().max(0.0) as usize,
                    across: true,
                };
                let tabs = Control::new(control_id, Id::ParticlesEnum, tabs)
                    .drives_when(drives.clone())
                    .role(SizeRole::Fill)
                    .inactive(inactive);
                controls.option_list(tabs, move |option| publish(option as f64, true))
            }
            Draw::Dropdown => {
                let options = parameter.options().iter().enumerate();
                let options: Vec<Choice> = options
                    .map(|(index, option)| Choice(index, option.label.clone()))
                    .collect();
                let selected = options.get(value.round().max(0.0) as usize).cloned();
                let dropdown = Control::new(control_id, Id::ParticlesEnum, Dropdown)
                    .drives_when(drives.clone())
                    .role(SizeRole::Fill)
                    .inactive(inactive);
                controls.dropdown(dropdown, options, selected, move |option| {
                    publish(option.0 as f64, true)
                })
            }
            Draw::Key => {
                let on = value != 0.0;
                let does = if on {
                    "Off brings them back"
                } else {
                    "all points leave"
                };
                let named = NamedKey {
                    name,
                    does: does.into(),
                };
                let named = Control::new(control_id, Id::ParticlesToggle, named)
                    .drives_when(drives.clone())
                    .role(fixed(size))
                    .inactive(inactive)
                    .lit(on);
                controls.named_key(named, publish(if on { 0.0 } else { 1.0 }, true))
            }
        };
        let widget = container(widget)
            .width(size.width)
            .height(size.height)
            .into();
        let mut place = corner::Place {
            typing: typed.is_some() && draw == Draw::Number,
            ..Default::default()
        };
        if matches!(draw, Draw::Dial | Draw::SmallDial) {
            place.sine = dial::sine_x(size, form);
        } else if draw == Draw::Slider {
            place.sine = Some(control::slider::after(name));
        }
        parameter_gesture::menu_at(app, place, widget, &subject)
    }
}

const fn fixed(size: Size) -> SizeRole {
    SizeRole::Fixed {
        width: size.width,
        height: size.height,
    }
}
