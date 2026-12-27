//! What can be changed about the part of the selected entry's message that is chosen on the display:
//! the entry's own path, or an argument's fields, in two rows of labels over controls.
use super::display::{self, Part};
use super::panel::INNER_WIDTH;
use super::{Action, view::msg};
use crate::app::App;
use crate::control::device_layout::labelled;
use crate::control::measure;
use crate::control::{
    Button, Dropdown, Face, Number, SizeRole, State, Text, Toggle, ValueFormat, argument_text,
};
use crate::control_focus::View;
use crate::drafts::{Control, ControlId, DefinitionField, DraftKey, SurfaceField};
use crate::info::Id;
use crate::messages::Message;
use crate::style::detail;
use iced::widget::{column, container, row, scrollable};
use iced::{Element, Length};
use qtable_engine::edit::{DefinitionEdit, FieldVariable};
use qtable_engine::model::{
    Control as FieldControl, DeviceId, EntryKey, EnumOption, FieldDef, FieldType, OscAddress,
    OscArgument, PathVariable, RangeEnd, SendMode, bound_arrow_limits,
};
use std::borrow::Cow;
use std::fmt;

/// An argument's Name, Type and Control keep one place whatever its kind, so changing its Control moves
/// none of them. An Enum's Default lies under its Name.
const NAME_WIDTH: f32 = 100.0;
const TYPE_WIDTH: f32 = 72.0;
const CONTROL_WIDTH: f32 = 84.0;
/// Those three and the gaps between them. An Enum's options stand at their right.
const OWN_FIELDS_WIDTH: f32 = NAME_WIDTH + TYPE_WIDTH + CONTROL_WIDTH + 2.0 * detail::CONTROL_GAP;
/// Between an Enum's own fields and its options.
const OPTIONS_GAP: f32 = 8.0;
/// Range, Min, Max, Default and Threshold, each a number box and room for its label.
const NUMBER_WIDTH: f32 = 56.0;
/// The room for the sentence beside a Toggle's Default or an argument's Variable.
const SENTENCE_GAP: f32 = 8.0;

#[derive(Clone, PartialEq)]
struct Pick<T>(T, String);
impl<T> fmt::Display for Pick<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.1)
    }
}

fn control_choice(control: FieldControl) -> Pick<FieldControl> {
    Pick(
        control,
        match control {
            FieldControl::NumberBox => "Number".into(),
            _ => format!("{control:?}"),
        },
    )
}

/// An item of the Control menu: a control of the argument's own, or Variable, which has the
/// argument send a variable's value in place of one of its own (decided 2026-12-23).
#[derive(Clone, Copy, Debug, PartialEq)]
enum ControlChoice {
    Own(FieldControl),
    Variable,
}

impl ControlChoice {
    fn of(field: &FieldDef) -> Self {
        if field.has_control() {
            Self::Own(field.control)
        } else {
            Self::Variable
        }
    }
}

/// The dim hint in an unnamed field's Name input; the name itself stays empty.
fn name_placeholder(field: &FieldDef, position: usize) -> Cow<'static, str> {
    if field.name.is_empty() {
        FieldDef::position_label(position).into()
    } else {
        "".into()
    }
}

fn show(value: f64) -> String {
    qtable_engine::model::format_float(value, None)
}

/// Which input edits a field's Default: chosen by the Type, with Enum's options the one
/// Control that changes it (a String Enum picks among its options).
#[derive(Debug, PartialEq)]
enum DefaultInput {
    Options,
    Bool,
    Number,
    Text,
}

fn default_input(field: &FieldDef) -> DefaultInput {
    match (field.control, field.value_type) {
        (FieldControl::Enum, _) => DefaultInput::Options,
        (_, FieldType::Bool) => DefaultInput::Bool,
        (_, FieldType::Float | FieldType::Int) => DefaultInput::Number,
        (_, FieldType::String) => DefaultInput::Text,
    }
}

/// The Control dropdown's items: what the engine allows for the argument's type and range, then
/// Variable, which every type but Bool can take.
fn control_choices(field: &FieldDef, parameter: bool) -> Vec<Pick<ControlChoice>> {
    let own = field
        .value_type
        .controls(parameter, field.range.is_some())
        .iter()
        .copied()
        .map(control_choice)
        .map(|Pick(control, label)| Pick(ControlChoice::Own(control), label));
    let variable = (field.value_type != FieldType::Bool)
        .then(|| Pick(ControlChoice::Variable, "Variable".into()));
    own.chain(variable).collect()
}

/// What choosing Variable in the Control menu gives `field`: the variable it takes already, else
/// this Surface's of the argument's own name, or a new one.
pub(in crate::device_chain) fn variable_for(
    app: &App,
    device: DeviceId,
    field: &FieldDef,
) -> FieldVariable {
    match &field.variable {
        Some(name) => FieldVariable::Named(name.clone()),
        None => FieldVariable::for_argument(app.project(), device, field),
    }
}

/// Whether × may take `field` from `fields`: a parameter keeps an argument with a control.
pub(super) fn removable(field: &FieldDef, fields: &[FieldDef], parameter: bool) -> bool {
    let another = |f: &FieldDef| f.key != field.key && f.has_control();
    !parameter || fields.iter().any(another)
}

/// The Variable dropdown's items: the Surface's variables whose values the argument can send, in
/// the order they were declared, then New Variable.
fn variable_choices(variables: &[PathVariable], field: &FieldDef) -> Vec<Pick<FieldVariable>> {
    variables
        .iter()
        .filter(|v| v.values.fits(field.value_type).is_ok())
        .map(|v| Pick(FieldVariable::Named(v.name.clone()), v.name.clone()))
        .chain([Pick(FieldVariable::New, "New Variable".into())])
        .collect()
}

/// Min and Max text: Int ranges show whole numbers, Float ranges their shortest decimals.
fn range_text(field: &FieldDef, value: f64) -> String {
    ValueFormat::field_bound(field).display(value)
}

struct Editor<'a> {
    app: &'a App,
    device: DeviceId,
    entry: EntryKey,
    location: View,
    index: usize,
}
impl<'a> Editor<'a> {
    fn key(&self, property: DefinitionField) -> DraftKey {
        DraftKey::Surface(self.device, SurfaceField::Definition(self.index, property))
    }
    fn action(&self, edit: DefinitionEdit) -> Message {
        msg(Action::Definition(self.device, edit))
    }
    fn button(
        &self,
        label: &'static str,
        name: &'static str,
        help: Id,
        enabled: bool,
        edit: DefinitionEdit,
    ) -> Element<'a, Message> {
        self.app.controls().button(
            Control::new(
                ControlId::field_action(self.location, self.key(DefinitionField::Name), name),
                help,
                Button {
                    face: Face::Text(label.into()),
                    latched: false,
                },
            )
            .enabled(enabled),
            self.action(edit),
        )
    }
    /// The argument shown.
    fn field(&self) -> Option<&'a FieldDef> {
        let (_, surface) = super::surface(self.app, self.device)?;
        let entry = super::entry(surface, &self.entry)?;
        super::entry_fields(&entry).get(self.index)
    }
    /// How arrows step a number field. Min and Max stop one step short of each other, so an arrow
    /// never makes a pair the engine would refuse; the step is a hundredth of the span (1 for
    /// whole numbers). The other fields take the plain steps.
    fn nudge(&self, property: DefinitionField) -> crate::control::Nudge {
        use crate::control::Nudge;
        let field = self.field();
        let whole = field.is_some_and(|f| f.value_type == FieldType::Int);
        let end = match property {
            DefinitionField::Min => Some(RangeEnd::Min),
            DefinitionField::Max => Some(RangeEnd::Max),
            _ => None,
        };
        let control = field.map(|f| f.control);
        match (end, field.and_then(|f| f.range)) {
            (Some(end), Some(pair)) => {
                let (low, high, step) = bound_arrow_limits(pair, end, whole);
                if whole {
                    Nudge::integer(low, high)
                } else {
                    Nudge::continuous(low, high, step)
                }
            }
            // A Default's arrows stop at the range's ends, as the Default may not leave it by
            // an arrow (a typed one moves the bound).
            (None, Some(pair))
                if property == DefinitionField::Default
                    && !matches!(control, Some(FieldControl::Enum | FieldControl::Toggle)) =>
            {
                if whole {
                    Nudge::integer(pair[0].ceil(), pair[1].floor())
                } else {
                    Nudge::continuous(pair[0], pair[1], 0.01)
                }
            }
            _ if whole && property != DefinitionField::Threshold => {
                Nudge::integer(f64::from(i32::MIN), f64::from(i32::MAX))
            }
            _ => Nudge::FLOAT,
        }
    }
    /// A typed property, `width` wide, under its label.
    #[allow(clippy::too_many_arguments)]
    fn input(
        &self,
        width: f32,
        label: impl iced::widget::text::IntoFragment<'a>,
        property: DefinitionField,
        stored: String,
        help: Id,
        numeric: bool,
        enabled: bool,
        placeholder: Cow<'static, str>,
    ) -> Element<'a, Message> {
        let input = self.bare(property, stored, help, numeric, enabled, placeholder);
        let state = State {
            enabled,
            ..State::default()
        };
        container(labelled(self.app.controls(), label, state, input))
            .width(width)
            .into()
    }
    /// `input` alone, as an option's row holds it under the column's heading.
    fn bare(
        &self,
        property: DefinitionField,
        stored: String,
        help: Id,
        numeric: bool,
        enabled: bool,
        placeholder: Cow<'static, str>,
    ) -> Element<'a, Message> {
        let controls = self.app.controls();
        let key = self.key(property);
        let value = self.app.drafts.values.get(&key).cloned().unwrap_or(stored);
        let bad = self.app.drafts.errors.contains_key(&key);
        let id = ControlId::field(self.location, key);
        let changed = move |v| msg(Action::Draft(key, v));
        let submit = msg(Action::Submit(key));
        if numeric {
            controls.number(
                Control::new(id, help, Number::new("0"))
                    .nudge(self.nudge(property))
                    .role(SizeRole::DeviceNumber)
                    .enabled(enabled)
                    .invalid(bad),
                &value,
                changed,
                submit,
                None,
            )
        } else {
            controls.text(
                Control::new(id, help, Text { placeholder })
                    .role(SizeRole::Fill)
                    .enabled(enabled)
                    .invalid(bad),
                &value,
                changed,
                submit,
            )
        }
    }
    #[allow(clippy::too_many_arguments)]
    fn picker<T: Clone + PartialEq + 'a>(
        &self,
        width: f32,
        label: &'static str,
        name: &'static str,
        help: Id,
        choices: Vec<Pick<T>>,
        current: T,
        edit: impl Fn(T) -> DefinitionEdit + 'a,
    ) -> Element<'a, Message> {
        let controls = self.app.controls();
        let device = self.device;
        let selected = choices.iter().find(|p| p.0 == current).cloned();
        let dropdown = controls.dropdown(
            Control::new(
                ControlId::field_action(self.location, self.key(DefinitionField::Name), name),
                help,
                Dropdown,
            )
            .belongs_to((&self.entry, self.field().map(|field| &field.key)))
            .role(SizeRole::Fill),
            choices,
            selected,
            move |p: Pick<T>| msg(Action::Definition(device, edit(p.0))),
        );
        container(labelled(controls, label, State::default(), dropdown))
            .width(width)
            .into()
    }
    /// Move left, move right and Remove, level with the controls beside them.
    fn arrange(
        &self,
        field: &FieldDef,
        fields: &[FieldDef],
        parameter: bool,
    ) -> Element<'a, Message> {
        let count = fields.len();
        let removable = removable(field, fields, parameter);
        let entry = self.entry.clone();
        let key = field.key.clone();
        row![
            self.button(
                "◀",
                "up",
                Id::SurfaceFieldMove,
                self.index > 0,
                DefinitionEdit::MoveField {
                    entry: entry.clone(),
                    field: key.clone(),
                    to: self.index.saturating_sub(1)
                }
            ),
            self.button(
                "▶",
                "down",
                Id::SurfaceFieldMove,
                self.index + 1 < count,
                DefinitionEdit::MoveField {
                    entry: entry.clone(),
                    field: key.clone(),
                    to: self.index + 1
                }
            ),
            self.button(
                "Remove",
                "remove",
                Id::SurfaceFieldRemove,
                removable,
                DefinitionEdit::RemoveField {
                    entry: entry.clone(),
                    field: key.clone()
                }
            ),
        ]
        .spacing(detail::CONTROL_GAP)
        .into()
    }
    /// The Variable dropdown of an argument that takes one.
    fn variable(&self, field: &FieldDef) -> Element<'a, Message> {
        let variables = super::surface(self.app, self.device)
            .map_or(&[][..], |(_, surface)| surface.variables());
        let (entry, key) = (self.entry.clone(), field.key.clone());
        self.picker(
            NAME_WIDTH,
            "Variable",
            "variable",
            Id::SurfaceFieldVariable,
            variable_choices(variables, field),
            variable_for(self.app, self.device, field),
            move |variable| DefinitionEdit::SetFieldVariable {
                entry: entry.clone(),
                field: key.clone(),
                variable,
            },
        )
    }
    /// Which other messages the variable an argument takes fills, by name, cut to `room`.
    fn also_fills(&self, field: &FieldDef, room: f32) -> Option<Element<'a, Message>> {
        let name = field.variable.as_ref()?;
        let (_, surface) = super::surface(self.app, self.device)?;
        let variable = surface.variables().iter().find(|v| v.name == *name)?;
        let own = super::entry(surface, &self.entry).map(|e| super::overview::name(&e));
        let others: Vec<&str> = super::overview::entries(surface)
            .filter(|found| super::overview::filled(surface, variable, found))
            .map(|found| super::overview::name(&found))
            .filter(|other| Some(*other) != own)
            .collect();
        let said = if others.is_empty() {
            format!("No other message takes {{{name}}}.")
        } else {
            format!("{{{name}}} also fills {}.", others.join(", "))
        };
        Some(self.sentence(said, room))
    }
    /// Words beside a control of the lower row.
    fn sentence(&self, said: String, room: f32) -> Element<'a, Message> {
        let face = measure::Face::canvas(detail::TEXT_SIZE as f32);
        let words = words(self.app, measure::fit_ellipsis(&said, room, face));
        container(words.wrapping(iced::widget::text::Wrapping::None))
            .height(detail::CONTROL_HEIGHT)
            .align_y(iced::alignment::Vertical::Center)
            .into()
    }
    /// The Default: a pick from an Enum's options or from False and True, else a typed value.
    fn default(&self, field: &'a FieldDef) -> Element<'a, Message> {
        let (entry, key) = (self.entry.clone(), field.key.clone());
        let set = move |default| DefinitionEdit::SetFieldDefault {
            entry: entry.clone(),
            field: key.clone(),
            default,
        };
        let input = default_input(field);
        match input {
            DefaultInput::Options => {
                let options = field.options.iter().enumerate();
                let picks = options.map(|(i, o)| Pick(i, o.label.clone())).collect();
                let current = field.default_value() as usize;
                let values: Vec<_> = field.options.iter().map(|o| o.value.clone()).collect();
                self.picker(
                    NAME_WIDTH,
                    "Default",
                    "default",
                    Id::SurfaceDefault,
                    picks,
                    current,
                    move |i| set(values[i].clone()),
                )
            }
            DefaultInput::Bool => self.picker(
                NAME_WIDTH,
                "Default",
                "default",
                Id::SurfaceDefault,
                vec![Pick(false, "False".into()), Pick(true, "True".into())],
                matches!(field.default, OscArgument::Bool(true)),
                move |on| set(OscArgument::Bool(on)),
            ),
            DefaultInput::Number | DefaultInput::Text => {
                let numeric = matches!(field.value_type, FieldType::Float | FieldType::Int);
                self.input(
                    if numeric { NUMBER_WIDTH } else { NAME_WIDTH },
                    "Default",
                    DefinitionField::Default,
                    argument_text(&field.default),
                    Id::SurfaceDefault,
                    numeric,
                    true,
                    "".into(),
                )
            }
        }
    }
    /// The lower row of a continuous number: Range (an event's switch; a parameter always has one),
    /// Min, Max, Default, and on a parameter Threshold, how small a change is held back.
    fn numbers(&self, field: &'a FieldDef, mode: Option<SendMode>) -> Element<'a, Message> {
        // Min and Max dim while the Range switch is off, and show the pair the switch brings back.
        let ranged = field.range.is_some();
        let range = field.range.unwrap_or_else(|| field.first_range());
        let bound = |label, property, help, value| {
            let value = range_text(field, value);
            self.input(
                NUMBER_WIDTH,
                label,
                property,
                value,
                help,
                true,
                ranged,
                "".into(),
            )
        };
        let switch = mode.is_none().then(|| {
            let proposed = field.range.is_none().then(|| field.first_range());
            let switch = self.app.controls().toggle(
                Control::new(
                    ControlId::field_action(self.location, self.key(DefinitionField::Min), "range"),
                    Id::SurfaceFieldRange,
                    Toggle {
                        label: "Range".into(),
                    },
                )
                .role(SizeRole::Fill)
                .lit(ranged),
                self.action(DefinitionEdit::SetFieldRange {
                    entry: self.entry.clone(),
                    field: field.key.clone(),
                    range: proposed,
                }),
            );
            container(switch).width(NUMBER_WIDTH)
        });
        // Every Frame is a send mode, not a kind, so it only dims the field.
        let threshold = (mode.is_some() && field.takes_threshold()).then(|| {
            self.input(
                NUMBER_WIDTH,
                "Threshold",
                DefinitionField::Threshold,
                show(field.threshold),
                Id::SurfaceThreshold,
                true,
                mode != Some(SendMode::EveryFrame),
                "".into(),
            )
        });
        lower(row![].push(switch))
            .push(bound("Min", DefinitionField::Min, Id::SurfaceMin, range[0]))
            .push(bound("Max", DefinitionField::Max, Id::SurfaceMax, range[1]))
            .push(self.default(field))
            .push(threshold)
            .into()
    }
    /// The argument's fields: what it is, then what its control needs. An Enum's options stand beside
    /// them, as high as the panel leaves under the display.
    fn block(
        &self,
        field: &'a FieldDef,
        fields: &[FieldDef],
        mode: Option<SendMode>,
    ) -> Element<'a, Message> {
        let parameter = mode.is_some();
        let entry = self.entry.clone();
        let key = field.key.clone();
        let types = [
            FieldType::Float,
            FieldType::Int,
            FieldType::Bool,
            FieldType::String,
        ]
        .into_iter()
        .map(|t| Pick(t, format!("{t:?}")))
        .collect();
        let type_picker = self.picker(
            TYPE_WIDTH,
            "Type",
            "type",
            Id::SurfaceFieldType,
            types,
            field.value_type,
            {
                let entry = entry.clone();
                let field = key.clone();
                move |value_type| DefinitionEdit::SetFieldType {
                    entry: entry.clone(),
                    field: field.clone(),
                    value_type,
                }
            },
        );
        let variable = variable_for(self.app, self.device, field);
        let control = self.picker(
            CONTROL_WIDTH,
            "Control",
            "control",
            Id::SurfaceFieldControl,
            control_choices(field, parameter),
            ControlChoice::of(field),
            move |choice| match choice {
                // Its own control again, with all it kept: this takes the variable away too.
                ControlChoice::Own(control) => DefinitionEdit::SetFieldControl {
                    entry: entry.clone(),
                    field: key.clone(),
                    control,
                },
                ControlChoice::Variable => DefinitionEdit::SetFieldVariable {
                    entry: entry.clone(),
                    field: key.clone(),
                    variable: variable.clone(),
                },
            },
        );
        // Its place stands where a label would: the field under it is its name.
        let name = self.input(
            NAME_WIDTH,
            format!("Argument {} of {}", self.index + 1, fields.len()),
            DefinitionField::Name,
            field.name.clone(),
            Id::SurfaceFieldName,
            false,
            true,
            name_placeholder(field, self.index),
        );
        let upper = lower(row![name, type_picker, control]);
        let arrange = self.arrange(field, fields, parameter);
        let space = || iced::widget::Space::new().width(Length::Fill);
        if field.has_control() && field.control == FieldControl::Enum {
            // An Enum's options define its values, so they stand where a range would.
            let own = column![upper, lower(row![self.default(field), space(), arrange])]
                .spacing(detail::CONTROL_GAP)
                .width(OWN_FIELDS_WIDTH);
            let options = column![self.add_option(field), self.options(field, parameter)];
            return row![own, options.spacing(detail::CONTROL_GAP)]
                .spacing(OPTIONS_GAP)
                .into();
        }
        let upper = upper.push(space()).push(arrange);
        let room = INNER_WIDTH - NAME_WIDTH - detail::CONTROL_GAP - SENTENCE_GAP;
        let beside = |control, said: Option<Element<'a, Message>>| {
            lower(row![
                control,
                iced::widget::Space::new().width(SENTENCE_GAP)
            ])
            .push(said)
        };
        let below: Element<'a, Message> = if !field.has_control() {
            // An argument that takes a variable shows which, and nothing more: its own default, range,
            // options and threshold are kept, unused, for when it has a control again.
            beside(self.variable(field), self.also_fills(field, room)).into()
        } else if field.takes_range() {
            self.numbers(field, mode)
        } else if field.control == FieldControl::Toggle {
            let sends = |value| qtable_engine::model::canonical_argument(&field.argument_at(value));
            let (off, on) = (sends(0.0), sends(1.0));
            let said = match mode {
                Some(_) => format!("Off sends {off}. On sends {on}."),
                None => format!("Sends {off} or {on}. The pad sends the one chosen."),
            };
            beside(self.default(field), Some(self.sentence(said, room))).into()
        } else {
            self.default(field)
        };
        column![upper, below].spacing(detail::CONTROL_GAP).into()
    }
    /// The options list's heading row: LABEL over the label fields, VALUE over the value fields
    /// (a String option sends its label, so it has none), and + Option at the row's end. The
    /// two columns are the rows' above, so the values start where Type and Control's labels do.
    fn add_option(&self, field: &'a FieldDef) -> Element<'a, Message> {
        use iced::widget::{Space, text};
        let mut options = field.options.clone();
        let next = EnumOption::next_unused(field.value_type, &field.options);
        let can_add = options.len() < 64 && next.is_some();
        if let Some(option) = next {
            options.push(option);
        }
        let heading = |label: &'static str| {
            text(label)
                .size(detail::HEADING_TEXT_SIZE)
                .color(self.app.theme.label_ink)
                .wrapping(text::Wrapping::None)
        };
        let value = if field.value_type == FieldType::String {
            heading("")
        } else {
            heading("VALUE")
        };
        let add = self.button(
            "+ Option",
            "add-option",
            Id::SurfaceOptionAdd,
            can_add,
            DefinitionEdit::SetFieldOptions {
                entry: self.entry.clone(),
                field: field.key.clone(),
                options,
            },
        );
        detail::pair(
            heading("LABEL"),
            row![value, Space::new().width(Length::Fill), add]
                .spacing(detail::CONTROL_GAP)
                .align_y(iced::Alignment::Center),
        )
        .height(detail::CONTROL_HEIGHT)
        .align_y(iced::Alignment::Center)
        .into()
    }
    /// The options, one row each under [`Self::add_option`]'s heading: the label field, the value
    /// field and × on the row's edge, every control on one 20 pt line. The tall part of an
    /// argument: the list scrolls inside the room the Range switch and Min/Max leave, its bar in
    /// the panel's right inset rather than in a gutter of its own.
    fn options(&self, field: &'a FieldDef, parameter: bool) -> Element<'a, Message> {
        use iced::widget::Space;
        let controls = self.app.controls();
        let field_of = |property, stored, help, numeric| {
            self.bare(property, stored, help, numeric, true, "".into())
        };
        let mut body = column![].spacing(detail::LABEL_GAP);
        for (index, option) in field.options.iter().enumerate() {
            let label = field_of(
                DefinitionField::OptionLabel(index),
                option.label.clone(),
                Id::SurfaceOptionLabel,
                false,
            );
            // A String option sends its Label, so it has no Value of its own to show.
            let value: Element<'a, Message> = if field.value_type == FieldType::String {
                Space::new().into()
            } else {
                field_of(
                    DefinitionField::OptionValue(index),
                    argument_text(&option.value),
                    Id::SurfaceOptionValue,
                    true,
                )
            };
            let mut options = field.options.clone();
            options.remove(index);
            // Give every option button its own focus identity.
            let remove = controls.button(
                Control::new(
                    ControlId::field_action(
                        self.location,
                        self.key(DefinitionField::OptionLabel(index)),
                        "remove",
                    ),
                    Id::SurfaceOptionRemove,
                    Button {
                        face: Face::Text("×".into()),
                        latched: false,
                    },
                )
                .enabled(field.options.len() > if parameter { 2 } else { 1 }),
                self.action(DefinitionEdit::SetFieldOptions {
                    entry: self.entry.clone(),
                    field: field.key.clone(),
                    options,
                }),
            );
            body = body.push(
                detail::pair(
                    label,
                    row![value, Space::new().width(Length::Fill), remove]
                        .spacing(detail::CONTROL_GAP)
                        .align_y(iced::Alignment::Center),
                )
                .height(detail::CONTROL_HEIGHT)
                .align_y(iced::Alignment::Center),
            );
        }
        let inset = f32::from(detail::PANEL_INSET);
        crate::control::reach::right(
            crate::control::viewport::scrolled(
                self.app.theme.pixels,
                container(body).padding(iced::Padding {
                    right: inset,
                    ..iced::Padding::ZERO
                }),
                |shown| {
                    scrollable(shown)
                        .direction(scrollable::Direction::Vertical(detail::column_scrollbar()))
                        .width(Length::Fill)
                        .height(Length::Fill)
                },
            ),
            inset,
        )
    }
}

/// A row of labels over controls, the controls on one line whether each has a label or not.
fn lower<'a>(row: iced::widget::Row<'a, Message>) -> iced::widget::Row<'a, Message> {
    row.spacing(detail::CONTROL_GAP)
        .align_y(iced::Alignment::End)
}

fn words<'a>(app: &App, words: String) -> iced::widget::Text<'a> {
    iced::widget::text(words)
        .size(detail::TEXT_SIZE)
        .color(app.theme.control_foreground)
}

pub(super) fn view<'a>(
    app: &'a App,
    device: DeviceId,
    entry: &EntryKey,
    fields: &'a [FieldDef],
    mode: Option<SendMode>,
    location: View,
) -> Element<'a, Message> {
    let part = display::part(app, device).unwrap_or(Part::Own);
    let mut at = fields.iter().enumerate();
    if let Some((index, field)) = at.find(|(_, f)| part == Part::Argument(f.key.clone())) {
        let editor = Editor {
            app,
            device,
            entry: entry.clone(),
            location,
            index,
        };
        return editor.block(field, fields, mode);
    }
    let Some((_, surface)) = super::surface(app, device) else {
        return iced::widget::Space::new().into();
    };
    if part != Part::Own {
        let shown = display::shown(app, device);
        let about = shown.and_then(|shown| display::about(surface, &shown, &part));
        return words(app, about.unwrap_or_default()).into();
    }
    let absolute = super::entry(surface, entry)
        .is_some_and(|e| matches!(super::entry_path(&e), OscAddress::Absolute(_)));
    let note = if absolute {
        "Absolute: sent as typed, with nothing in front."
    } else {
        "Sent under the Target Path and every Path above it. Absolute would send it as typed."
    };
    column![]
        .push(super::view::own_path(app, device, entry, location))
        .push(words(app, note.into()))
        .spacing(detail::CONTROL_GAP)
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn number_box_choice_uses_the_complete_short_label() {
        let choice = control_choice(FieldControl::NumberBox);
        assert_eq!(choice.0, FieldControl::NumberBox);
        assert_eq!(choice.to_string(), "Number");
    }

    #[test]
    fn unnamed_fields_hint_their_position_and_named_ones_do_not() {
        let mut field = FieldDef::new(
            qtable_engine::model::FieldKey("f2".into()),
            FieldType::Float,
            true,
        );
        assert_eq!(name_placeholder(&field, 1), "Arg 2");
        assert!(field.name.is_empty());
        field.name = "Level".into();
        assert_eq!(name_placeholder(&field, 1), "");
    }

    fn field(value_type: FieldType, control: FieldControl) -> FieldDef {
        let mut field = FieldDef::new(
            qtable_engine::model::FieldKey("f1".into()),
            value_type,
            false,
        );
        field.control = control;
        field
    }

    #[test]
    fn default_input_follows_the_type_and_only_enum_overrides_it() {
        use DefaultInput::*;
        for (value_type, control, input) in [
            (FieldType::Float, FieldControl::Slider, Number),
            (FieldType::Float, FieldControl::NumberBox, Number),
            (FieldType::Float, FieldControl::Toggle, Number),
            (FieldType::Int, FieldControl::NumberBox, Number),
            (FieldType::Int, FieldControl::Toggle, Number),
            (FieldType::Bool, FieldControl::Toggle, Bool),
            (FieldType::String, FieldControl::Text, Text),
            (FieldType::String, FieldControl::Enum, Options),
            (FieldType::Int, FieldControl::Enum, Options),
        ] {
            assert_eq!(
                default_input(&field(value_type, control)),
                input,
                "{value_type:?} {control:?}"
            );
        }
    }

    #[test]
    fn the_control_dropdown_offers_all_five_on_an_unranged_number() {
        for value_type in [FieldType::Float, FieldType::Int] {
            let unranged = field(value_type, FieldControl::NumberBox);
            assert_eq!(unranged.range, None);
            let labels: Vec<_> = control_choices(&unranged, false)
                .into_iter()
                .map(|Pick(_, label)| label)
                .collect();
            assert_eq!(
                labels,
                ["Slider", "Dial", "Number", "Toggle", "Enum", "Variable"]
            );
        }
    }

    #[test]
    fn a_bool_is_offered_no_variable_and_a_string_is() {
        let offers = |field: &FieldDef| {
            control_choices(field, true)
                .iter()
                .any(|p| p.0 == ControlChoice::Variable)
        };
        assert!(!offers(&field(FieldType::Bool, FieldControl::Toggle)));
        assert!(offers(&field(FieldType::String, FieldControl::Enum)));
        assert!(offers(&field(FieldType::Int, FieldControl::NumberBox)));
    }

    #[test]
    fn the_variable_dropdown_lists_those_that_fit_then_a_new_one() {
        use qtable_engine::model::{VariableKey, VariableValues};
        let variables: Vec<PathVariable> = [("track", "0..999"), ("side", "left, right")]
            .into_iter()
            .map(|(name, values)| {
                PathVariable::new(
                    VariableKey(name.into()),
                    name,
                    VariableValues::parse(values).unwrap(),
                )
            })
            .collect();
        let listed = |value_type, control| {
            variable_choices(&variables, &field(value_type, control))
                .into_iter()
                .map(|Pick(_, label)| label)
                .collect::<Vec<_>>()
        };
        for number in [FieldType::Int, FieldType::Float] {
            assert_eq!(
                listed(number, FieldControl::NumberBox),
                ["track", "New Variable"]
            );
        }
        assert_eq!(
            listed(FieldType::String, FieldControl::Text),
            ["track", "side", "New Variable"]
        );
    }

    #[test]
    fn int_ranges_show_whole_numbers_and_floats_keep_decimals() {
        let int = field(FieldType::Int, FieldControl::NumberBox);
        assert_eq!(range_text(&int, 0.0), "0");
        assert_eq!(range_text(&int, 1.0), "1");
        assert_eq!(range_text(&int, -12.0), "-12");
        let float = field(FieldType::Float, FieldControl::NumberBox);
        assert_eq!(range_text(&float, 0.0), "0.00");
        assert_eq!(range_text(&float, 1.0), "1.00");
    }
}
