//! iced adapter: one constructor per kind. Each builds the widget, sizes it from its role,
//! styles it from the kind's `look`, registers its help and wraps it for focus, so call sites
//! no longer repeat those steps.
use super::canvas::Hosted;
use super::completion::Completing;
use super::help::{self, HelpId, Hover, Identity};
use super::path_field::{CURSOR_FLOOR, PathFrame, PrefixText, measure};
use super::path_readout::{PathReadout, SpanLine};
use super::picker::Picker;
use super::text_field::{LineKeys, OfText, TextField};
use super::{
    Activator, Button, Control, ControlKind, Dropdown, Face, Glyph, Interaction, Look, MultiFace,
    NAME_MAX_WIDTH, Number, PathField, Readout, State, Text, Theme, Toggle, Unit, ViewTab,
};
use crate::control::pixels::{Canvas, Frame, Pixels};
use crate::control_focus::{ControlFocus, ControlId, ControlKey, Outlines};
use crate::style::VALUE_FONT;
use crate::style::detail::{
    BLOCK_LINE_GAP, COMPACT_TEXT_SIZE, CONTROL_HEIGHT, INLINE_ROW_HEIGHT, TEXT_SIZE,
};
use iced::widget::canvas::{Geometry, Program};
use iced::widget::tooltip::{Position, Tooltip};
use iced::widget::{Space, button, container, pick_list, text, text_input};
use iced::{Border, Color, Element, Length, Rectangle, Renderer, alignment, mouse};
use std::borrow::Borrow;

/// The keys of a line of a stack, of the text it holds.
type LineKeysOf<'e, M> = Box<OfText<'e, LineKeys<M>>>;

/// The room an arrow takes at the end of a path field: its centre as far from the frame as a chooser's.
const PATH_ARROW: f32 = 2.0 * super::arrow::CENTRE_INSET;
/// How much wider a split button is than its word alone: the arrow, the line before it and the frame.
pub(crate) const SPLIT_ARROW: f32 = PATH_ARROW + 2.0;

/// What a path field may end in.
enum PathEnd<'e, M> {
    /// The Absolute switch, and what it sends.
    Absolute(M),
    Menu(ArrowMenu<'e, String, M>),
}

/// The list that an arrow at the end of a control opens: a path field's, whose rows may change by
/// themselves while it is open, or a split button's.
pub(crate) struct ArrowMenu<'e, T, M> {
    /// What may be chosen, and what its row has beside it.
    pub rows: Vec<(T, super::picker::Extra)>,
    /// The control's width: the list stands under all of it.
    pub width: f32,
    pub on_choose: Box<dyn Fn(T) -> M + 'e>,
}

/// How an arrow behaves at the end of its control.
struct ArrowEnd {
    enabled: bool,
    /// Whose list it opens (`Picker::owner`).
    owner: u64,
    height: f32,
    /// The rows change by themselves (`Picker::live`).
    live: bool,
    /// Down opens the list too.
    down: bool,
    /// The fill under the pointer, where the control around the arrow doesn't show it.
    hovered: Color,
}

/// At each side of a figure drawn on a picture.
pub(crate) const FIGURE_PADDING: f32 = 3.0;

/// Padding inside every tooltip bubble (unified from 4 and 6 px, shared tooltips 2026-10-16).
const TOOLTIP_PADDING: u16 = 6;
/// Widest a tooltip bubble grows before its text wraps.
const TOOLTIP_MAX_WIDTH: u32 = 600;

/// The one tooltip: `trigger` with a bubble of `label` at `position`, in the shared bubble style
/// and `TEXT_SIZE`. An empty label opens no bubble. Hand-built `iced::widget::tooltip` bubbles are a
/// departure from the library.
pub(crate) fn tooltip<'a, M: 'a>(
    theme: &Theme,
    trigger: impl Into<Element<'a, M>>,
    label: impl text::IntoFragment<'a>,
    position: Position,
) -> Element<'a, M> {
    let theme = *theme;
    let label = label.into_fragment();
    let bubble: Element<'a, M> = if label.is_empty() {
        iced::widget::Space::new().into()
    } else {
        container(text(label).size(TEXT_SIZE))
            .padding(TOOLTIP_PADDING)
            .max_width(TOOLTIP_MAX_WIDTH)
            .style(move |_| crate::style::tooltip(&theme))
            .into()
    };
    Tooltip::new(trigger, bubble, position).into()
}

/// `tooltip` whose bubble comes and goes with the text: `None` shows nothing, but the widget
/// keeps its place in the tree, so a trigger with state of its own (a canvas) keeps that state.
pub(crate) fn tooltip_if<'a, M: 'a>(
    theme: &Theme,
    trigger: impl Into<Element<'a, M>>,
    label: Option<String>,
    position: Position,
) -> Element<'a, M> {
    tooltip(theme, trigger, label.unwrap_or_default(), position)
}

/// A kind's colours for each pointer state, computed once so style closures stay `'static`.
#[derive(Clone, Copy)]
pub(crate) struct Looks {
    pub(super) idle: Look,
    pub(super) hovered: Look,
    pub(super) pressed: Look,
    pub(super) disabled: Look,
    /// What was typed is refused.
    refused: bool,
    pub(super) theme: Theme,
}

impl Looks {
    pub(crate) fn of(kind: &dyn ControlKind, theme: &Theme, state: State) -> Self {
        let disabled = State {
            enabled: false,
            ..state
        };
        Self {
            idle: kind.look(theme, state, Interaction::Idle),
            hovered: kind.look(theme, state, Interaction::Hovered),
            pressed: kind.look(theme, state, Interaction::Pressed),
            disabled: kind.look(theme, disabled, Interaction::Idle),
            refused: state.invalid,
            theme: *theme,
        }
    }

    /// Whether what was typed is refused, so that the field's frame is a thicker one.
    pub(super) fn refused(&self) -> bool {
        self.refused
    }

    /// A field's frame, inside the field's own size. A refused one has square corners: iced's software
    /// renderer, the fallback where there is no graphics card, loses most of a border whose corners are
    /// rounded by no more than half its width.
    pub(super) fn field_border(&self, color: Color) -> Border {
        let (points, corner) = if self.refused {
            (super::kinds::REFUSED_FRAME, 0.0)
        } else {
            (1.0, crate::style::detail::CORNER_CONTROL)
        };
        Border {
            color,
            width: self.theme.pixels.line(points),
            radius: corner.into(),
        }
    }

    /// The control's idle plate (fill, ink, frame and lit accent), for a caller that checks it.
    #[cfg(test)]
    pub(crate) fn idle_look(&self) -> Look {
        self.idle
    }

    /// The ink of a chooser face's arrow: the face's text ink, dimmed while disabled.
    pub(crate) fn arrow_ink(&self, enabled: bool) -> Color {
        if enabled {
            self.idle.ink
        } else {
            self.disabled.ink
        }
    }

    pub(super) fn for_button(&self, status: button::Status) -> Look {
        match status {
            button::Status::Active => self.idle,
            button::Status::Hovered => self.hovered,
            button::Status::Pressed => self.pressed,
            button::Status::Disabled => self.disabled,
        }
    }
}

/// Latched toggle: a 1 px frame and square corners.
pub(crate) fn toggle_style(looks: Looks) -> impl Fn(&iced::Theme, button::Status) -> button::Style {
    move |_, status| {
        let look = looks.for_button(status);
        button::Style {
            background: Some(look.fill.into()),
            text_color: look.ink,
            border: Border {
                color: look.frame,
                width: looks.theme.pixels.line(1.0),
                radius: 0.0.into(),
            },
            ..Default::default()
        }
    }
}

/// Round latched switch: the Toggle's colours on a circle. It keeps its idle look under the
/// pointer, as the device Activator always has.
pub(crate) fn activator_style(
    looks: Looks,
    size: f32,
) -> impl Fn(&iced::Theme, button::Status) -> button::Style {
    move |_, status| {
        let look = match status {
            button::Status::Disabled => looks.disabled,
            _ => looks.idle,
        };
        button::Style {
            background: Some(look.fill.into()),
            border: Border {
                color: look.frame,
                width: looks.theme.pixels.line(1.0),
                radius: (size / 2.0).into(),
            },
            ..Default::default()
        }
    }
}

/// Flat latched toggle for region switches. The hover surface replaces the boxed
/// toggle's hover frame, while a lit switch retains its on fill.
pub(crate) fn flat_toggle_style(
    theme: &Theme,
    state: State,
) -> impl Fn(&iced::Theme, button::Status) -> button::Style + use<> {
    let mut looks = Looks::of(
        &Toggle {
            label: String::new(),
        },
        theme,
        state,
    );
    if state.enabled && state.lit == super::Lit::Off {
        looks.hovered.fill = theme.surface_highlight;
    }
    flat_style(looks)
}

/// Flat action button, 1 px rounding, as in Live's top bar: a frame only in a theme that gives one.
pub(crate) fn flat_style(looks: Looks) -> impl Fn(&iced::Theme, button::Status) -> button::Style {
    move |_, status| {
        let look = looks.for_button(status);
        button::Style {
            background: Some(look.fill.into()),
            text_color: look.ink,
            border: Border {
                color: looks.theme.mark_frame,
                width: if looks.theme.mark().is_some() {
                    looks.theme.pixels.line(1.0)
                } else {
                    0.0
                },
                radius: crate::style::detail::CORNER_CONTROL.into(),
            },
            ..Default::default()
        }
    }
}

/// A view tab: square, unframed (the bar draws the rules between tabs).
fn view_tab_style(looks: Looks) -> impl Fn(&iced::Theme, button::Status) -> button::Style {
    move |_, status| {
        let look = looks.for_button(status);
        button::Style {
            background: Some(look.fill.into()),
            text_color: look.ink,
            border: Border::default(),
            ..Default::default()
        }
    }
}

pub(crate) fn field_style(
    looks: Looks,
) -> impl Fn(&iced::Theme, text_input::Status) -> text_input::Style {
    move |_, status| {
        let look = match status {
            text_input::Status::Active => looks.idle,
            text_input::Status::Hovered => looks.hovered,
            text_input::Status::Focused { .. } => looks.pressed,
            text_input::Status::Disabled => looks.disabled,
        };
        text_input::Style {
            background: look.fill.into(),
            border: looks.field_border(look.frame),
            icon: look.ink,
            placeholder: looks.theme.text_disabled,
            value: look.ink,
            selection: super::theme::faded(look.accent, crate::style::detail::TEXT_SELECTION_ALPHA),
        }
    }
}

/// The padding of a chooser's closed face: the text clears the arrow at the right
/// (`arrow::TEXT_CLEARANCE`), which `arrow::over` draws.
fn face_padding(vertical: f32) -> iced::Padding {
    iced::Padding {
        top: vertical,
        bottom: vertical,
        left: 4.0,
        right: super::arrow::TEXT_CLEARANCE,
    }
}

/// The boxed picker and its menu. Its face has no arrow of its own: wrap it in `arrow::over`.
pub(crate) fn picker<'a, T, L, M>(
    looks: Looks,
    options: L,
    selected: Option<T>,
    on_select: impl Fn(T) -> M + 'a,
) -> Picker<'a, T, M>
where
    T: ToString + PartialEq + Clone + 'a,
    L: Borrow<[T]>,
    M: Clone + 'a,
{
    let frame = move |color| Border {
        color,
        width: looks.theme.pixels.line(1.0),
        radius: 0.0.into(),
    };
    Picker::new(
        options,
        selected,
        on_select,
        (VALUE_FONT, TEXT_SIZE.into(), face_padding(2.0)),
        move |status| {
            let look = match status {
                pick_list::Status::Opened { .. } => looks.pressed,
                pick_list::Status::Hovered => looks.hovered,
                pick_list::Status::Active => looks.idle,
            };
            pick_list::Style {
                text_color: look.ink,
                placeholder_color: looks.theme.text_disabled,
                handle_color: look.ink,
                background: look.fill.into(),
                border: frame(look.frame),
            }
        },
        // The list takes the shared popup panel and ink (`control::menu`).
        (looks.theme, looks.idle.accent),
    )
    .line(CONTROL_HEIGHT - 4.0)
}

/// A text or number field with the shared value typography.
pub(crate) fn field<'a, M: Clone + 'a>(
    looks: Looks,
    placeholder: &str,
    value: &str,
) -> TextField<'a, M> {
    TextField::new(placeholder, value)
        .font(VALUE_FONT)
        .size(TEXT_SIZE)
        .padding([2, 4])
        .style(field_style(looks))
}

/// A toggle's label, centred, in value typography (or compact strip text).
pub(crate) fn toggle_label<'a>(
    label: impl text::IntoFragment<'a>,
    compact: bool,
) -> text::Text<'a> {
    // Fill the button so the label centres in a wide toggle.
    let label = text(label)
        .align_x(alignment::Horizontal::Center)
        .wrapping(text::Wrapping::None)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_y(alignment::Vertical::Center);
    if compact {
        label.size(COMPACT_TEXT_SIZE)
    } else {
        label.font(VALUE_FONT).size(TEXT_SIZE)
    }
}

/// A button or view tab in a strip shorter than a control takes a compact Toggle's label, so it
/// reads beside the toggles it shares the strip with.
pub(super) fn compact_label(role: super::SizeRole) -> bool {
    matches!(role, super::SizeRole::Fixed { height, .. } if height < CONTROL_HEIGHT)
}

/// The transport glyph inside a flat button.
struct GlyphCanvas {
    pixels: Pixels,
    glyph: Glyph,
    ink: Color,
}

impl<M> Program<M> for GlyphCanvas {
    type State = ();

    fn draw(
        &self,
        _: &(),
        renderer: &Renderer,
        _: &iced::Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, self.pixels, bounds.size());
        self.glyph
            .paint(&mut frame, Rectangle::with_size(bounds.size()), self.ink);
        vec![frame.into_geometry()]
    }
}

/// What a control publishes for help hover and focus, in each view's message type.
pub(crate) trait ControlMessage<Key: ControlKey>: Clone {
    fn info(hover: Hover<Key::Help>) -> Self;
    fn focused(id: ControlId<Key>) -> Self;
    fn commit_number() -> Self;
    /// Enter submitted a text field: the app releases the keyboard if the value was accepted.
    fn field_entered() -> Self;
}

/// Builds controls for one window from its theme and focus.
#[derive(Clone, Copy)]
pub(crate) struct Controls<'a, Key: ControlKey> {
    pub(super) theme: Theme,
    pub(super) focus: &'a ControlFocus<Key>,
    pub(super) subject: Option<&'a <Key::Help as HelpId>::Subject>,
    shift: bool,
    /// Another part of the window has the keyboard, so Return is not the focused control's.
    keyboard_elsewhere: bool,
}

impl<'a, Key: ControlKey> Controls<'a, Key> {
    /// The control that has the keyboard.
    pub(crate) fn current(&self) -> Option<ControlId<Key>> {
        self.focus.current()
    }

    /// Whether `id` has the keyboard.
    pub(crate) fn has(&self, id: ControlId<Key>) -> bool {
        self.focus.has(id)
    }

    pub(crate) fn new(theme: Theme, focus: &'a ControlFocus<Key>) -> Self {
        Self {
            theme,
            focus,
            subject: None,
            shift: false,
            keyboard_elsewhere: false,
        }
    }

    /// The theme these controls draw in, for a shared part that isn't one of them.
    pub(crate) fn theme(&self) -> Theme {
        self.theme
    }

    /// A 1 px rule in this control set's theme (`control::rule`).
    pub(crate) fn rule<'e, M: 'e>(
        &self,
        axis: super::rule::Axis,
        level: super::rule::Level,
    ) -> Element<'e, M> {
        super::rule::rule(&self.theme, axis, level)
    }

    pub(crate) fn shift(mut self, shift: bool) -> Self {
        self.shift = shift;
        self
    }

    /// Whether a menu or a name being typed has the keyboard: no control takes Return meanwhile.
    pub(crate) fn keyboard_elsewhere(mut self, elsewhere: bool) -> Self {
        self.keyboard_elsewhere = elsewhere;
        self
    }

    /// Focus for a control that Return presses, while Return is its to take.
    /// The focus that outlines these controls, in their theme.
    pub(super) fn outlines(&self) -> Outlines<'a, Key> {
        self.focus.outlines(self.theme)
    }

    pub(super) fn wrap_enter<'e, M: ControlMessage<Key> + 'e>(
        &self,
        id: ControlId<Key>,
        state: State,
        content: impl Into<Element<'e, M>>,
        on_enter: M,
    ) -> Element<'e, M> {
        let (enabled, invalid) = (state.enabled, state.invalid);
        if self.keyboard_elsewhere {
            return self
                .outlines()
                .wrap(id, enabled, invalid, content, M::focused);
        }
        self.outlines()
            .wrap_enter(id, enabled, invalid, content, M::focused, on_enter)
    }

    /// Give this group of controls contextual help about a model subject.
    pub(crate) fn about(mut self, subject: &'a <Key::Help as HelpId>::Subject) -> Self {
        self.subject = Some(subject);
        self
    }

    pub(super) fn help<'e, M: ControlMessage<Key> + 'e>(
        &self,
        element: impl Into<Element<'e, M>>,
        identity: Identity<Key::Help>,
    ) -> Element<'e, M> {
        help::widget_with(element, identity, self.subject.cloned(), M::info)
    }

    /// The ink of a label or readout: the field kind's enabled/disabled ink. Only `enabled`
    /// dims it; `inactive` (an inactive device's editable control) leaves it alone, as in Live.
    pub(crate) fn label_ink(&self, state: State) -> Color {
        Text {
            placeholder: "".into(),
        }
        .look(&self.theme, state, Interaction::Idle)
        .ink
    }

    /// Labels and readouts share the field kind's enabled/disabled ink.
    pub(crate) fn readout<'e>(
        &self,
        label: impl text::IntoFragment<'e>,
        state: State,
    ) -> text::Text<'e> {
        text(label).size(TEXT_SIZE).color(self.label_ink(state))
    }

    pub(crate) fn labelled<'e, M: 'e>(
        &self,
        label: impl text::IntoFragment<'e>,
        state: State,
        content: impl Into<Element<'e, M>>,
    ) -> iced::widget::Column<'e, M> {
        iced::widget::column![self.readout(label, state), content.into()]
            .spacing(crate::style::detail::LABEL_GAP)
            .width(Length::Fill)
    }

    /// A clipped label of `label_width` at the left of one 22 px row, as the Surface editor has.
    pub(crate) fn inline<'e, M: 'e>(
        &self,
        label: impl text::IntoFragment<'e>,
        label_width: f32,
        state: State,
        content: impl Into<Element<'e, M>>,
    ) -> iced::widget::Row<'e, M> {
        iced::widget::row![
            container(self.readout(label, state).wrapping(text::Wrapping::None))
                .width(label_width)
                .clip(true),
            content.into()
        ]
        .spacing(crate::style::detail::LABEL_GAP)
        .align_y(iced::Alignment::Center)
        .height(INLINE_ROW_HEIGHT)
        .width(Length::Fill)
    }

    /// Help and focus, the last two steps of every constructor.
    fn finish<'e, K, M: ControlMessage<Key> + 'e>(
        &self,
        control: &Control<K, Key>,
        element: impl Into<Element<'e, M>>,
    ) -> Element<'e, M> {
        let element = self.help(element, control.identity.clone());
        self.finish_focus(control, element)
    }

    /// `finish` for an element that already carries its help.
    fn finish_focus<'e, K, M: ControlMessage<Key> + 'e>(
        &self,
        control: &Control<K, Key>,
        element: impl Into<Element<'e, M>>,
    ) -> Element<'e, M> {
        self.outlines().wrap(
            control.id,
            control.state.enabled,
            control.state.invalid,
            element,
            M::focused,
        )
    }

    /// Focus for a control whose widget needs its own styling (the clip name on its colour).
    pub(crate) fn wrap<'e, M: ControlMessage<Key> + 'e>(
        &self,
        id: ControlId<Key>,
        invalid: bool,
        element: impl Into<Element<'e, M>>,
    ) -> Element<'e, M> {
        self.outlines().wrap(id, true, invalid, element, M::focused)
    }

    pub(crate) fn toggle<'e, M: ControlMessage<Key> + 'e>(
        &self,
        control: Control<Toggle, Key>,
        on_press: M,
    ) -> Element<'e, M> {
        let compact = control.role.is_compact();
        let looks = Looks::of(&control.kind, &self.theme, control.state);
        let mut widget = button(toggle_label(control.kind.label.clone(), compact))
            .width(control.role.width())
            .height(control.role.height().unwrap_or(CONTROL_HEIGHT))
            .padding(if compact { [0, 0] } else { [2, 4] })
            .style(toggle_style(looks));
        if control.state.enabled {
            widget = widget.on_press(on_press.clone());
        }
        let widget = self.help(widget, control.identity.clone());
        self.wrap_enter(control.id, control.state, widget, on_press)
    }

    /// A round, unlabelled on/off switch (a device's Activator), sized by its kind's role.
    /// Enter does not press it, and it has no hover look.
    pub(crate) fn activator<'e, M: ControlMessage<Key> + 'e>(
        &self,
        control: Control<Activator, Key>,
        on_press: M,
    ) -> Element<'e, M> {
        let size = match control.role {
            super::SizeRole::Fixed { width, .. } => width,
            _ => crate::style::detail::DEVICE_ACTIVATOR_SIZE,
        };
        let looks = Looks::of(&control.kind, &self.theme, control.state);
        let mut widget = button(Space::new().width(size).height(size))
            .width(size)
            .height(size)
            .padding(0)
            .style(activator_style(looks, size));
        if control.state.enabled {
            widget = widget.on_press(on_press);
        }
        let element = self.help(widget, control.identity.clone());
        // The focus stroke follows the circle, as the button's own frame does.
        self.outlines().wrap_as(
            control.id,
            control.state.enabled,
            control.state.invalid,
            crate::control_focus::Outline::Round,
            element,
            M::focused,
        )
    }

    /// A unit chip. Its height fills the row it sits in, so it matches the field beside it.
    pub(crate) fn unit<'e, M: ControlMessage<Key> + 'e>(
        &self,
        control: Control<Unit, Key>,
    ) -> Element<'e, M> {
        let look = control
            .kind
            .look(&self.theme, control.state, Interaction::Idle);
        let width = control.role.width();
        let chip = container(
            text(control.kind.label)
                .size(COMPACT_TEXT_SIZE)
                .color(look.ink),
        )
        .width(width)
        .height(Length::Fill)
        .center_x(width)
        .center_y(Length::Fill)
        .style(move |_| container::Style {
            background: Some(look.fill.into()),
            ..Default::default()
        });
        self.help(chip, control.identity.clone())
    }

    pub(crate) fn button<'e, M: ControlMessage<Key> + 'e>(
        &self,
        control: Control<Button, Key>,
        on_press: M,
    ) -> Element<'e, M> {
        let face = self.button_face(&control, on_press, 0.0);
        self.finish(&control, face)
    }

    /// A button's face, with `end` px kept clear at its right.
    fn button_face<'e, M: ControlMessage<Key> + 'e>(
        &self,
        control: &Control<Button, Key>,
        on_press: M,
        end: f32,
    ) -> button::Button<'e, M> {
        let looks = Looks::of(&control.kind, &self.theme, control.state);
        let (content, padding): (Element<'e, M>, [u16; 2]) = match &control.kind.face {
            // The label sits in the middle of the box, as Live's buttons set it, whatever the
            // role's width; only a button that shrinks to its label has nothing to centre in. A
            // compact (fixed-size) role also has tight padding, as a compact Toggle does.
            Face::Text(label) => {
                let label = text(label.clone())
                    .wrapping(text::Wrapping::None)
                    .height(Length::Fill)
                    .align_y(alignment::Vertical::Center);
                let label = if compact_label(control.role) {
                    label.size(COMPACT_TEXT_SIZE)
                } else {
                    label.size(TEXT_SIZE).font(VALUE_FONT)
                };
                let padding = if control.role.is_compact() {
                    [2, 4]
                } else {
                    [2, 8]
                };
                if control.role.width() == Length::Shrink {
                    (label.into(), padding)
                } else {
                    (
                        label
                            .width(Length::Fill)
                            .align_x(alignment::Horizontal::Center)
                            .into(),
                        padding,
                    )
                }
            }
            Face::Link(linked) => (
                iced::widget::row![
                    Canvas::new(
                        self.theme.pixels,
                        GlyphCanvas {
                            pixels: self.theme.pixels,
                            glyph: if *linked {
                                Glyph::Linked
                            } else {
                                Glyph::Unlinked
                            },
                            ink: looks.idle.ink
                        }
                    )
                    .width(Glyph::SIZE)
                    .height(Glyph::SIZE),
                    text(if *linked { "Linked" } else { "Unlinked" }).size(TEXT_SIZE)
                ]
                .spacing(4)
                .align_y(alignment::Vertical::Center)
                .into(),
                [2, 6],
            ),
            Face::Glyph(glyph) => (
                Canvas::new(
                    self.theme.pixels,
                    GlyphCanvas {
                        pixels: self.theme.pixels,
                        glyph: *glyph,
                        ink: looks.idle.ink,
                    },
                )
                .width(Length::Fixed(Glyph::SIZE))
                .height(Length::Fixed(Glyph::SIZE))
                .into(),
                match control.role {
                    // Too narrow for the usual sides: the glyph sits in the middle.
                    super::SizeRole::Fixed { width, height } if width < Glyph::SIZE + 20.0 => {
                        [height, width].map(|side| ((side - Glyph::SIZE) / 2.0).max(0.0) as u16)
                    }
                    _ => [3, 10],
                },
            ),
        };
        let mut padding = iced::Padding::from(padding);
        padding.right += end;
        let mut widget = button(content)
            .width(control.role.width())
            .height(control.role.height().unwrap_or(CONTROL_HEIGHT))
            .padding(padding)
            .clip(true)
            .style(flat_style(looks));
        if control.state.enabled {
            widget = widget.on_press(on_press);
        }
        widget
    }

    /// One focus target for a musical time, using the numeric backend for drafts/IME.
    /// The descriptor supplies help; the kind knows nothing of the Info View.
    pub(crate) fn time_field<'e, M: ControlMessage<Key> + 'e>(
        &self,
        control: Control<super::TimeField, Key>,
        value: &str,
        on_input: impl Fn(String) -> M + 'e,
        on_submit: M,
    ) -> Element<'e, M> {
        let number = Number {
            time_field: Some(control.kind),
            ..Number::new("")
        };
        self.number(
            Control {
                id: control.id,
                identity: control.identity,
                kind: number,
                role: control.role,
                state: control.state,
                input_id: control.input_id,
                default: None,
                nudge: None,
                owner: control.owner,
            },
            value,
            on_input,
            on_submit,
            None,
        )
    }

    pub(crate) fn number<'e, M: ControlMessage<Key> + 'e>(
        &self,
        control: Control<Number, Key>,
        value: &str,
        on_input: impl Fn(String) -> M + 'e,
        on_submit: M,
        on_reset: Option<M>,
    ) -> Element<'e, M> {
        let looks = Looks::of(&control.kind, &self.theme, control.state);
        let block = matches!(control.role, super::SizeRole::Block { .. });
        let centred = block || control.role.is_compact();
        let on_input = std::rc::Rc::new(on_input);
        let changed = on_input.clone();
        let drafted = on_input.clone();
        let reset_input = move |text: String| drafted(text);
        let mut widget = field(looks, &control.kind.placeholder, value)
            .width(control.role.width())
            .height(control.role.height().unwrap_or(CONTROL_HEIGHT));
        if control.state.enabled {
            widget = widget
                .on_input(move |s| changed(s))
                .on_submit(on_submit)
                .on_enter(M::field_entered());
        }
        let input_id = control
            .input_id
            .clone()
            .or_else(|| control.id.field_key().map(|k| k.input_id()));
        if let Some(id) = input_id.clone() {
            widget = widget.id(id);
        }
        let picture = match control.kind.surface {
            super::kinds::NumberSurface::Picture(side) => Some(side),
            _ => None,
        };
        widget = if let Some(side) = picture {
            widget
                .size(COMPACT_TEXT_SIZE)
                .padding([0.0, FIGURE_PADDING])
                .align_x(side)
        } else if control.role.is_compact() {
            widget
                .size(COMPACT_TEXT_SIZE)
                .padding([2, 3])
                .align_x(alignment::Horizontal::Center)
        } else if centred {
            widget.align_x(alignment::Horizontal::Center)
        } else {
            widget.align_x(alignment::Horizontal::Right)
        };
        let number = super::number_input::NumberInput::new(
            widget,
            value,
            control.kind.placeholder.clone(),
            looks,
            control.kind.surface,
            if control.role.is_compact() {
                COMPACT_TEXT_SIZE
            } else {
                TEXT_SIZE
            },
        )
        .enabled(control.state.enabled)
        .selected(self.focus.has(control.id))
        .nudge(
            control.nudge.unwrap_or(super::Nudge::FLOAT),
            move |s| on_input(s),
            M::commit_number(),
        )
        .adjust_text(control.kind.adjust_text.clone())
        .around(control.kind.around)
        .moved(control.kind.moved)
        .time_field(control.kind.time_field, input_id);
        let widget = Element::new(match picture {
            Some(side) => number.font(iced::Font::DEFAULT).aligned(side),
            None if centred => number.aligned(alignment::Horizontal::Center),
            None => number,
        });
        // A double click returns the field to its default. It is checked before the text input
        // sees the press, so it replaces the word selection a double click would make.
        // The caller's own reset message wins; otherwise a declared default is typed into the
        // draft and committed, as a drag step is.
        let on_reset: Option<Vec<M>> = on_reset.map(|m| vec![m]).or_else(|| {
            control.default.map(|default| {
                vec![
                    reset_input(qtable_engine::model::format_float(default, Some(4))),
                    M::commit_number(),
                ]
            })
        });
        let widget = match on_reset.filter(|_| control.state.enabled) {
            Some(on_reset) => {
                let reset = super::double_click::ResetOnDoubleClick::new(widget, on_reset);
                Element::new(reset)
            }
            None => widget,
        };
        let outline = if control.kind.time_field.is_some() {
            crate::control_focus::Outline::Corners
        } else if control.kind.surface == super::kinds::NumberSurface::Chrome {
            crate::control_focus::Outline::None
        } else {
            crate::control_focus::Outline::Box
        };
        let widget = self.help(widget, control.identity.clone());
        self.outlines().wrap_as(
            control.id,
            control.state.enabled,
            control.state.invalid,
            outline,
            widget,
            M::focused,
        )
    }

    /// A numeric readout uses the same painter and surface as an editable Number,
    /// without taking focus or accepting input.
    pub(crate) fn number_readout<'e, M: ControlMessage<Key> + 'e>(
        &self,
        control: Control<Number, Key>,
        value: &str,
        font: iced::Font,
        size: u32,
    ) -> Element<'e, M> {
        let looks = Looks::of(&control.kind, &self.theme, control.state);
        let input = field(looks, &control.kind.placeholder, value)
            .width(control.role.width())
            .height(control.role.height().unwrap_or(CONTROL_HEIGHT))
            .size(size)
            .align_x(alignment::Horizontal::Right);
        let widget = super::number_input::NumberInput::new(
            input,
            value,
            control.kind.placeholder.clone(),
            looks,
            control.kind.surface,
            size,
        )
        .enabled(control.state.enabled)
        .read_only()
        .font(font);
        self.help(Element::new(widget), control.identity.clone())
    }

    /// A value in a recessed box that takes no focus and accepts no input. The one readout:
    /// regular roles sit on the 20 px field row in `TEXT_SIZE`; a compact role (the Session
    /// strip) uses `COMPACT_TEXT_SIZE` and tighter padding. Disabled dims the ink.
    pub(crate) fn readout_box<'e, M: ControlMessage<Key> + 'e>(
        &self,
        control: Control<Readout, Key>,
        value: impl Into<String>,
    ) -> Element<'e, M> {
        let look = Looks::of(&control.kind, &self.theme, control.state).idle;
        let pixels = self.theme.pixels;
        let compact = control.role.is_compact();
        let (size, padding) = if compact {
            (COMPACT_TEXT_SIZE, [2, 3])
        } else {
            (TEXT_SIZE, [2, 4])
        };
        let value = text(value.into())
            .size(size)
            .font(VALUE_FONT)
            .color(look.ink)
            .width(Length::Fill)
            .align_x(control.kind.align)
            .wrapping(text::Wrapping::None);
        let face = container(value)
            .padding(padding)
            .width(control.role.width())
            .height(control.role.height().unwrap_or(CONTROL_HEIGHT))
            .align_y(alignment::Vertical::Center)
            .style(move |_| container::Style {
                background: Some(look.fill.into()),
                border: Border {
                    color: look.frame,
                    width: pixels.line(1.0),
                    ..Default::default()
                },
                ..Default::default()
            });
        self.help(face, control.identity.clone())
    }

    pub(crate) fn text<'e, M: ControlMessage<Key> + 'e>(
        &self,
        control: Control<Text, Key>,
        value: &str,
        on_input: impl Fn(String) -> M + 'e,
        on_submit: M,
    ) -> Element<'e, M> {
        self.text_completing(control, value, on_input, on_submit, None)
    }

    /// A text field that offers what may be typed in it.
    pub(crate) fn text_completing<'e, M: ControlMessage<Key> + 'e>(
        &self,
        control: Control<Text, Key>,
        value: &str,
        on_input: impl Fn(String) -> M + 'e,
        on_submit: M,
        completing: Option<Completing<'e, M>>,
    ) -> Element<'e, M> {
        let line = (None, completing);
        let (face, control) = self.text_face(control, value, on_input, on_submit, line);
        self.finish_focus(&control, face)
    }

    /// One line of a stack of text fields (`stack`): a text field without its own focus
    /// outline, answering `keys` while it holds the keyboard.
    pub(crate) fn text_line<'e, M: ControlMessage<Key> + 'e>(
        &self,
        control: Control<Text, Key>,
        value: &str,
        on_input: impl Fn(String) -> M + 'e,
        on_submit: M,
        keys: impl Fn(&str) -> LineKeys<M> + 'e,
        completing: Option<Completing<'e, M>>,
    ) -> Element<'e, M> {
        let line = (Some(Box::new(keys) as LineKeysOf<'e, M>), completing);
        self.text_face(control, value, on_input, on_submit, line).0
    }

    /// A text field with its help, before the focus outline: the face and the control back.
    fn text_face<'e, M: ControlMessage<Key> + 'e>(
        &self,
        control: Control<Text, Key>,
        value: &str,
        on_input: impl Fn(String) -> M + 'e,
        on_submit: M,
        (keys, completing): (Option<LineKeysOf<'e, M>>, Option<Completing<'e, M>>),
    ) -> (Element<'e, M>, Control<Text, Key>) {
        let looks = Looks::of(&control.kind, &self.theme, control.state);
        let mut widget = field(looks, &control.kind.placeholder, value)
            .width(control.role.width())
            .height(control.role.height().unwrap_or(CONTROL_HEIGHT));
        if control.role.is_compact() {
            // A field in a title strip: the compact text size and the compact numeric padding.
            widget = widget.size(COMPACT_TEXT_SIZE).padding([2, 3]);
        }
        if control.state.enabled {
            widget = widget
                .on_input(on_input)
                .on_submit(on_submit)
                .on_enter(M::field_entered())
                .completing(completing);
            if let Some(keys) = keys {
                widget = widget.lines(keys);
            }
        }
        if let Some(id) = control
            .input_id
            .clone()
            .or_else(|| control.id.field_key().map(|k| k.input_id()))
        {
            widget = widget.id(id);
        }
        let face: Element<'e, M> = if control.role == super::SizeRole::Name {
            container(widget).max_width(NAME_MAX_WIDTH).into()
        } else {
            widget.into()
        };
        (self.help(face, control.identity.clone()), control)
    }

    /// A path field: the dim inherited prefix, the editable piece, "+N" for further
    /// destinations and an optional Absolute toggle, in one frame.
    /// `on_focus` runs when the dim part is pressed; it should focus the input and put the
    /// cursor at its start.
    pub(crate) fn path<
        'e,
        M: ControlMessage<Key> + 'e,
        S: Clone + Into<Option<<Key::Help as HelpId>::Subject>>,
    >(
        &self,
        control: Control<PathField<S>, Key>,
        value: &str,
        on_input: impl Fn(String) -> M + 'e,
        on_submit: M,
        on_focus: M,
        on_absolute: Option<M>,
    ) -> Element<'e, M> {
        let end = on_absolute.map(PathEnd::Absolute);
        self.path_ending(control, value, on_input, (on_submit, on_focus), end)
    }

    /// `path`, with an arrow at its right that opens `menu` under the whole field.
    pub(crate) fn path_with_menu<
        'e,
        M: ControlMessage<Key> + 'e,
        S: Clone + Into<Option<<Key::Help as HelpId>::Subject>>,
    >(
        &self,
        control: Control<PathField<S>, Key>,
        value: &str,
        on_input: impl Fn(String) -> M + 'e,
        on: (M, M),
        menu: ArrowMenu<'e, String, M>,
    ) -> Element<'e, M> {
        self.path_ending(control, value, on_input, on, Some(PathEnd::Menu(menu)))
    }

    fn path_ending<
        'e,
        M: ControlMessage<Key> + 'e,
        S: Clone + Into<Option<<Key::Help as HelpId>::Subject>>,
    >(
        &self,
        control: Control<PathField<S>, Key>,
        value: &str,
        on_input: impl Fn(String) -> M + 'e,
        (on_submit, on_focus): (M, M),
        end: Option<PathEnd<'e, M>>,
    ) -> Element<'e, M> {
        let (id, enabled, invalid) = (control.id, control.state.enabled, control.state.invalid);
        let on_submit = Box::new(move |_: &str| on_submit.clone());
        let element = self.path_face(control, value, on_input, (on_submit, on_focus), end, None);
        self.outlines()
            .wrap(id, enabled, invalid, element, M::focused)
    }

    /// One line of a stack of path fields (`stack`): a path field without its own focus
    /// outline, answering `keys` while it holds the keyboard.
    pub(crate) fn path_line<
        'e,
        M: ControlMessage<Key> + 'e,
        S: Clone + Into<Option<<Key::Help as HelpId>::Subject>>,
    >(
        &self,
        control: Control<PathField<S>, Key>,
        value: &str,
        on_input: impl Fn(String) -> M + 'e,
        // `on_submit` is of the line's text as it is submitted.
        (on_submit, on_focus): (impl Fn(&str) -> M + 'e, M),
        keys: impl Fn(&str) -> LineKeys<M> + 'e,
        completing: Option<Completing<'e, M>>,
    ) -> Element<'e, M> {
        self.path_face(
            control,
            value,
            on_input,
            (Box::new(on_submit), on_focus),
            None,
            Some((Box::new(keys), completing)),
        )
    }

    /// A stack of line fields (`path_line`, `text_line`), one under another, as one control:
    /// one focus outline round them all, under `id`.
    pub(crate) fn stack<'e, M: ControlMessage<Key> + 'e>(
        &self,
        id: ControlId<Key>,
        enabled: bool,
        invalid: bool,
        lines: Vec<Element<'e, M>>,
    ) -> Element<'e, M> {
        let column = iced::widget::Column::with_children(lines)
            .spacing(BLOCK_LINE_GAP)
            .width(Length::Fill);
        self.outlines()
            .wrap(id, enabled, invalid, column, M::focused)
    }

    fn path_face<
        'e,
        M: ControlMessage<Key> + 'e,
        S: Clone + Into<Option<<Key::Help as HelpId>::Subject>>,
    >(
        &self,
        control: Control<PathField<S>, Key>,
        value: &str,
        on_input: impl Fn(String) -> M + 'e,
        (on_submit, on_focus): (Box<OfText<'e, M>>, M),
        end: Option<PathEnd<'e, M>>,
        line: Option<(LineKeysOf<'e, M>, Option<Completing<'e, M>>)>,
    ) -> Element<'e, M> {
        let height = control.role.height().unwrap_or(CONTROL_HEIGHT);
        let compact = control.role.is_compact();
        let size = if compact {
            COMPACT_TEXT_SIZE
        } else {
            TEXT_SIZE
        };
        let looks = Looks::of(&control.kind, &self.theme, control.state);
        let dim = self.theme.text_disabled;
        let style = field_style(looks);
        let mut input = TextField::new(control.kind.input_placeholder(), value)
            .font(VALUE_FONT)
            .size(size)
            .padding(iced::Padding {
                top: 2.0,
                right: if compact { 3.0 } else { 4.0 },
                bottom: 2.0,
                left: 0.0,
            })
            .width(Length::Fill)
            .height(height - 2.0)
            .style(move |theme, status| text_input::Style {
                background: Color::TRANSPARENT.into(),
                border: Border::default(),
                ..style(theme, status)
            });
        if control.state.enabled {
            input = input
                .on_input(on_input)
                .on_submit_text(on_submit)
                .on_enter(M::field_entered());
            if let Some((keys, completing)) = line {
                input = input.lines(keys).completing(completing);
            }
        }
        if let Some(id) = control
            .input_id
            .clone()
            .or_else(|| control.id.field_key().map(|k| k.input_id()))
        {
            input = input.id(id);
        }
        let more = (control.kind.prefix.more > 0).then(|| format!("+{}", control.kind.prefix.more));
        let reserved =
            (measure(value, iced::Pixels(size as f32)) + if compact { 3.0 } else { 4.0 } + 1.0)
                .ceil()
                .max(CURSOR_FLOOR)
                + more
                    .as_ref()
                    .map_or(0.0, |s| measure(s, iced::Pixels(size as f32)).ceil() + 6.0)
                + if control.kind.absolute.is_some() {
                    55.0
                } else if matches!(end, Some(PathEnd::Menu(_))) {
                    PATH_ARROW
                } else {
                    0.0
                };
        let mut row = iced::widget::row![
            iced::widget::Space::new().width(4),
            Element::from(PrefixText::new(
                control.kind.prefix.segments.clone(),
                reserved,
                size,
                self.theme,
                control.state.enabled
            )),
            input,
        ]
        .align_y(iced::Alignment::Center);
        if let Some(more) = more {
            row = row.push(
                container(text(more).font(VALUE_FONT).size(size).color(dim))
                    .padding([0, 3])
                    .height(Length::Fill)
                    .align_y(iced::alignment::Vertical::Center),
            );
        }
        let (on_absolute, menu) = match end {
            Some(PathEnd::Absolute(message)) => (Some(message), None),
            Some(PathEnd::Menu(menu)) => (None, Some(menu)),
            None => (None, None),
        };
        // The part at the end that takes its own presses.
        let ends = control.kind.absolute.is_some() || menu.is_some();
        if let Some(on) = control.kind.absolute {
            let toggle = Toggle {
                label: "Absolute".into(),
            };
            let state = State {
                lit: if on { super::Lit::On } else { super::Lit::Off },
                invalid: false,
                ..control.state
            };
            let looks = Looks::of(&toggle, &self.theme, state);
            let mut button = button(toggle_label(toggle.label, true))
                .width(Length::Fixed(54.0))
                .height(height - 2.0)
                .padding([0, 0])
                .style(toggle_style(looks));
            if let (true, Some(message)) = (control.state.enabled, on_absolute) {
                button = button.on_press(message);
            }
            let divider =
                container(self.rule(super::rule::Axis::Vertical, super::rule::Level::Light))
                    .height(height - 2.0);
            row = row.push(divider).push(button);
        }
        if let Some(menu) = menu {
            row = row.push(self.path_arrow(&control, value, menu, looks, height - 2.0));
        }
        let frame = PathFrame::new(
            row,
            looks,
            control.role.width(),
            height,
            control.state.enabled.then_some(on_focus),
            ends,
            (control.kind.end_when_idle).then(|| (value.to_owned(), iced::Pixels(size as f32))),
        )
        .flash(
            (control.kind.flash.clone()).map(|piece| super::path_field::Flash {
                value: value.to_owned(),
                piece,
                size: iced::Pixels(size as f32),
            }),
        );
        help::widget_with(
            Element::from(frame),
            control.identity.clone(),
            control.kind.subject.clone().into(),
            M::info,
        )
    }

    /// The arrow at the end of a path field, and the list it opens.
    fn path_arrow<'e, M: ControlMessage<Key> + 'e, S>(
        &self,
        control: &Control<PathField<S>, Key>,
        value: &str,
        menu: ArrowMenu<'e, String, M>,
        looks: Looks,
        height: f32,
    ) -> Element<'e, M> {
        let mut options = menu.rows.iter().map(|(option, _)| option);
        let selected = options.find(|option| *option == value).cloned();
        let end = ArrowEnd {
            enabled: control.state.enabled,
            owner: super::hash((control.id, &control.identity.drives, control.owner)),
            height,
            live: true,
            down: false,
            hovered: Color::TRANSPARENT,
        };
        self.end_arrow(menu, selected, looks, end)
    }

    /// The arrow a control ends in, and the list it opens under the whole control, whose frame is 1 px.
    fn end_arrow<'e, T, M: ControlMessage<Key> + 'e>(
        &self,
        menu: ArrowMenu<'e, T, M>,
        selected: Option<T>,
        looks: Looks,
        end: ArrowEnd,
    ) -> Element<'e, M>
    where
        T: ToString + PartialEq + Clone + 'e,
    {
        let ink = looks.arrow_ink(end.enabled);
        if !end.enabled {
            let face = Space::new().width(PATH_ARROW).height(end.height);
            return super::arrow::over(face, PATH_ARROW, self.theme.pixels, ink);
        }
        let ArrowMenu {
            rows,
            width,
            on_choose,
        } = menu;
        let (options, extras): (Vec<_>, Vec<_>) = rows.into_iter().unzip();
        // The control shows what is chosen, if anything is, and its frame is the control's.
        let clear = move |status| pick_list::Style {
            text_color: Color::TRANSPARENT,
            placeholder_color: Color::TRANSPARENT,
            handle_color: Color::TRANSPARENT,
            background: match status {
                pick_list::Status::Active => Color::TRANSPARENT,
                pick_list::Status::Hovered | pick_list::Status::Opened { .. } => end.hovered,
            }
            .into(),
            border: Border::default(),
        };
        let mut face = Picker::new(
            options,
            selected,
            on_choose,
            (VALUE_FONT, TEXT_SIZE.into(), face_padding(1.0)),
            clear,
            (looks.theme, looks.idle.accent),
        )
        .line(end.height - 2.0)
        .width(PATH_ARROW)
        .extras(extras)
        .owner(end.owner)
        .down(end.down)
        .left(width - PATH_ARROW - 1.0);
        if end.live {
            face = face.live();
        }
        super::arrow::over(face, PATH_ARROW, self.theme.pixels, ink)
    }

    /// A button that does the usual thing at once, and ends in an arrow that lists the others (decided
    /// 2026-12-30). It is `menu.width` wide, the arrow included (`SPLIT_ARROW`). One stop by keyboard:
    /// while it is selected Return presses it and Down opens the list.
    pub(crate) fn split_button<'e, T, M: ControlMessage<Key> + 'e>(
        &self,
        control: Control<Button, Key>,
        on_press: M,
        menu: ArrowMenu<'e, T, M>,
    ) -> Element<'e, M>
    where
        T: ToString + PartialEq + Clone + 'e,
    {
        let looks = Looks::of(&control.kind, &self.theme, control.state);
        let height = control.role.height().unwrap_or(CONTROL_HEIGHT);
        let width = menu.width;
        let end = ArrowEnd {
            enabled: control.state.enabled,
            owner: super::hash((control.id, &control.identity.drives, control.owner)),
            height: height - 2.0,
            live: false,
            down: self.focus.has(control.id) && !self.keyboard_elsewhere,
            hovered: looks.hovered.fill,
        };
        let line = container(self.rule(super::rule::Axis::Vertical, super::rule::Level::Light))
            .height(height - 2.0);
        let arrow = iced::widget::row![line, self.end_arrow(menu, None, looks, end)];
        let arrow = container(arrow).padding(1).align_right(Length::Fill);
        let word = self.button_face(&control, on_press.clone(), SPLIT_ARROW);
        let split = iced::widget::stack![word.width(Length::Fill), arrow]
            .width(width)
            .height(height);
        let split = self.help(split, control.identity.clone());
        self.wrap_enter(control.id, control.state, split, on_press)
    }

    /// A path read-out: a composed message as flat text in the path inks, inset as a path
    /// field's text sits so nothing shifts when a row swaps one for the other. It takes no
    /// focus; hovering gives the Info View its entry and subject.
    pub(crate) fn path_readout<
        'e,
        M: ControlMessage<Key> + 'e,
        S: Clone + Into<Option<<Key::Help as HelpId>::Subject>>,
    >(
        &self,
        control: Control<PathReadout<S>, Key>,
    ) -> Element<'e, M> {
        let line = SpanLine::new(&control.kind, TEXT_SIZE, self.theme, control.state.enabled);
        let face = container(Element::from(line))
            .width(control.role.width())
            .height(CONTROL_HEIGHT)
            .align_y(alignment::Vertical::Center)
            .clip(true);
        help::widget_with(
            face,
            control.identity.clone(),
            control.kind.subject.clone().into(),
            M::info,
        )
    }

    /// Live's view switch (the Detail View's Notes | Envelopes | MPE): equal tabs side by side
    /// with a 1 px dark rule around and between them, the shown one (lit) lifted. Each tab is a
    /// control of its own, with its own id, help and focus; Enter on a selected tab presses it.
    pub(crate) fn view_tabs<'e, M: ControlMessage<Key> + 'e>(
        &self,
        tabs: impl IntoIterator<Item = (Control<ViewTab, Key>, M)>,
    ) -> Element<'e, M> {
        self.tabs_along(super::rule::Axis::Horizontal, tabs)
    }

    /// `view_tabs` one under another, as Live's Settings window has them at its left.
    pub(crate) fn view_tab_column<'e, M: ControlMessage<Key> + 'e>(
        &self,
        tabs: impl IntoIterator<Item = (Control<ViewTab, Key>, M)>,
    ) -> Element<'e, M> {
        self.tabs_along(super::rule::Axis::Vertical, tabs)
    }

    fn tabs_along<'e, M: ControlMessage<Key> + 'e>(
        &self,
        axis: super::rule::Axis,
        tabs: impl IntoIterator<Item = (Control<ViewTab, Key>, M)>,
    ) -> Element<'e, M> {
        let mut bar: Vec<Element<'e, M>> = vec![];
        let mut rule = None;
        for (control, on_press) in tabs {
            let looks = Looks::of(&control.kind, &self.theme, control.state);
            rule.get_or_insert(looks.idle.frame);
            // A tab in a strip shorter than a control reads at the strip's other controls' size.
            let label = text(control.kind.label.clone())
                .size(if compact_label(control.role) {
                    COMPACT_TEXT_SIZE
                } else {
                    TEXT_SIZE
                })
                .wrapping(text::Wrapping::None)
                .align_x(alignment::Horizontal::Center)
                .align_y(alignment::Vertical::Center)
                .width(Length::Fill)
                .height(Length::Fill);
            let mut widget = button(label)
                .width(control.role.width())
                .height(control.role.height().unwrap_or(CONTROL_HEIGHT))
                .padding([2, 4])
                .style(view_tab_style(looks));
            if control.state.enabled {
                widget = widget.on_press(on_press.clone());
            }
            let widget = self.help(widget, control.identity.clone());
            bar.push(self.wrap_enter(control.id, control.state, widget, on_press));
        }
        let rule = rule.unwrap_or(self.theme.control_contrast_frame);
        let line = self.theme.pixels.line(1.0);
        let bar: Element<'e, M> = match axis {
            super::rule::Axis::Horizontal => iced::widget::row(bar).spacing(line).into(),
            super::rule::Axis::Vertical => iced::widget::column(bar).spacing(line).into(),
        };
        container(bar)
            .padding(self.theme.pixels.line(1.0))
            .style(move |_| container::Style {
                background: Some(rule.into()),
                ..Default::default()
            })
            .into()
    }

    /// The closed face of the checklist multi-select: pips, then the text and a ▾.
    pub(crate) fn multi_face<'e, M: ControlMessage<Key> + 'e>(
        &self,
        control: Control<MultiFace, Key>,
        on_open: M,
    ) -> Element<'e, M> {
        use super::multi_select::MAX_PIPS;
        let looks = Looks::of(&control.kind, &self.theme, control.state);
        let mut content = iced::widget::row![]
            .spacing(2)
            .align_y(iced::Alignment::Center);
        if let Some(mark) = control.kind.led.slot() {
            content = content.push(
                iced::widget::container(super::automation_mark::dot(mark, &self.theme)).padding(
                    iced::Padding {
                        right: super::automation_mark::FACE_GAP,
                        ..iced::Padding::ZERO
                    },
                ),
            );
        }
        for pip in control.kind.pips.iter().take(MAX_PIPS) {
            content = content.push(super::multi_select::pip(&self.theme, *pip));
        }
        let (name, colour) = (control.kind.text.clone(), control.kind.text_colour);
        let label = move |name: String| {
            let label = text(name)
                .size(TEXT_SIZE)
                .font(VALUE_FONT)
                .wrapping(text::Wrapping::None);
            match colour {
                Some(colour) => label.color(colour),
                None => label,
            }
        };
        // A chooser of a set width may be given less by a narrow bar (`drop_whole`'s `yielding`), so
        // its name fits itself to the room it gets.
        let content = if matches!(control.role, super::SizeRole::Fixed { .. }) {
            let gap = 2.0;
            content.push(
                iced::widget::responsive(move |room| {
                    let face = super::measure::Face::picker(TEXT_SIZE.into());
                    let room = room.width - gap;
                    label(super::measure::fit_ellipsis_kept(&name, room, face)).into()
                })
                .height(Length::Shrink),
            )
        } else {
            content
                .push(label(name))
                .push(iced::widget::Space::new().width(Length::Fill))
        };
        let mut widget = button(content.push(super::arrow::alone(
            self.theme.pixels,
            looks.arrow_ink(control.state.enabled),
        )))
        .width(control.role.width())
        .height(CONTROL_HEIGHT)
        .padding([2, 4])
        .style(toggle_style(looks));
        if control.state.enabled {
            widget = widget.on_press(on_open);
        }
        self.finish(&control, widget)
    }

    pub(crate) fn dropdown<'e, T, L, M: ControlMessage<Key> + 'e>(
        &self,
        control: Control<Dropdown, Key>,
        options: L,
        selected: Option<T>,
        on_select: impl Fn(T) -> M + 'e,
    ) -> Element<'e, M>
    where
        T: ToString + PartialEq + Clone + 'e,
        L: Borrow<[T]> + 'e,
    {
        self.dropdown_inner(control, options, selected, None, Vec::new(), on_select)
    }

    /// `dropdown`, showing `placeholder` in disabled ink while nothing is chosen.
    pub(crate) fn dropdown_with_placeholder<'e, T, L, M: ControlMessage<Key> + 'e>(
        &self,
        control: Control<Dropdown, Key>,
        options: L,
        selected: Option<T>,
        placeholder: String,
        on_select: impl Fn(T) -> M + 'e,
    ) -> Element<'e, M>
    where
        T: ToString + PartialEq + Clone + 'e,
        L: Borrow<[T]> + 'e,
    {
        self.dropdown_inner(
            control,
            options,
            selected,
            Some(placeholder),
            Vec::new(),
            on_select,
        )
    }

    /// `dropdown`, whose list has more on its rows than their names: `extras`, in the options' order.
    pub(crate) fn dropdown_with_extras<'e, T, L, M: ControlMessage<Key> + 'e>(
        &self,
        control: Control<Dropdown, Key>,
        options: L,
        extras: Vec<super::picker::Extra>,
        selected: Option<T>,
        on_select: impl Fn(T) -> M + 'e,
    ) -> Element<'e, M>
    where
        T: ToString + PartialEq + Clone + 'e,
        L: Borrow<[T]> + 'e,
    {
        self.dropdown_inner(control, options, selected, None, extras, on_select)
    }

    fn dropdown_inner<'e, T, L, M: ControlMessage<Key> + 'e>(
        &self,
        control: Control<Dropdown, Key>,
        options: L,
        selected: Option<T>,
        placeholder: Option<String>,
        extras: Vec<super::picker::Extra>,
        on_select: impl Fn(T) -> M + 'e,
    ) -> Element<'e, M>
    where
        T: ToString + PartialEq + Clone + 'e,
        L: Borrow<[T]> + 'e,
    {
        let looks = Looks::of(&control.kind, &self.theme, control.state);
        if !control.state.enabled {
            // A pick list cannot be disabled, so show its closed face without the list.
            let face = selected
                .map(|value| value.to_string())
                .or(placeholder)
                .unwrap_or_default();
            let widget = button(
                iced::widget::row![
                    text(face).size(TEXT_SIZE).font(VALUE_FONT),
                    iced::widget::Space::new().width(Length::Fill),
                    super::arrow::alone(self.theme.pixels, looks.arrow_ink(false)),
                ]
                .align_y(iced::Alignment::Center),
            )
            .width(control.role.width())
            .padding(if control.role.height().is_some() {
                [1, 4]
            } else {
                [2, 4]
            })
            .style(toggle_style(looks));
            let widget = widget.height(control.role.height().unwrap_or(CONTROL_HEIGHT));
            return self.finish(&control, widget);
        }
        let width = control.role.width();
        let owner = super::hash((control.id, &control.identity.drives, control.owner));
        let mut widget = picker(looks, options, selected, on_select)
            .width(width)
            .extras(extras)
            .owner(owner);
        if let Some(placeholder) = placeholder {
            widget = widget.placeholder(placeholder);
        }
        if let Some(height) = control.role.height() {
            // A fixed role (a title strip's 16 px) sets the closed face's height: a pixel of
            // padding above and below, and a line as tall as what remains.
            widget = widget.padding(face_padding(1.0)).line(height - 2.0);
        }
        self.finish(
            &control,
            super::arrow::over(widget, width, self.theme.pixels, looks.arrow_ink(true)),
        )
    }

    /// A horizontal slider with its value over it. Dragging publishes `on_change` relative to
    /// the press; release or window blur publishes `on_release` only after a value change.
    /// A click only claims focus, leaving the existing exact-value typing path available.
    pub(crate) fn slider<'e, M: ControlMessage<Key> + 'e>(
        &self,
        control: Control<super::Slider, Key>,
        on_change: impl Fn(f64) -> M + 'e,
        on_release: impl Fn(f64) -> M + 'e,
    ) -> Element<'e, M> {
        let role = control.role;
        let (id, help, state) = (control.id, control.identity.clone(), control.state);
        let widget = Canvas::new(
            self.theme.pixels,
            super::slider::Hosted {
                focused: self.focus.has(id),
                shift: self.shift,
                control,
                theme: self.theme,
                on_change,
                on_release,
            },
        )
        .width(role.width())
        .height(role.height().map_or(Length::Shrink, Length::Fixed));
        let widget = self.help(widget, help);
        self.outlines().wrap_as(
            id,
            state.enabled,
            state.invalid,
            crate::control_focus::Outline::Corners,
            widget,
            M::focused,
        )
    }

    /// A pad over two numbers. `drives` is what each axis drives, X then Y: Map Mode maps the pad's two
    /// halves, and no hand takes it while it does (`live` false). `places` are its number boxes', X then Y, and
    /// `figures` those drawn here.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn xy_pad<'e, M: ControlMessage<Key> + 'e>(
        &self,
        control: Control<super::XyPad, Key>,
        size: iced::Size,
        live: bool,
        drives: [Option<qtable_engine::model::ControlRef>; 2],
        places: [iced::Rectangle; 2],
        path: Option<(super::xy_path::Course<'e>, bool)>,
        figures: [Option<iced::Rectangle>; 2],
        on_change: impl Fn(super::xy_pad::Set) -> M + 'e,
        on_release: impl Fn(super::xy_pad::Set) -> M + 'e,
        on_figure: impl Fn(usize) -> M + 'e,
    ) -> Element<'e, M> {
        let (id, help, state) = (control.id, control.identity.help, control.state);
        let widget = Canvas::new(
            self.theme.pixels,
            super::xy_pad::Hosted {
                focused: self.focus.has(id),
                shift: self.shift,
                live,
                path,
                control,
                theme: self.theme,
                on_change,
                on_release,
                figures,
                on_figure,
            },
        )
        .width(size.width)
        .height(size.height);
        let numbers = help::DeclaredNumbers::new(super::xy_pad::NAMES, places, drives.clone());
        let parts = super::xy_pad::halves(size).into_iter().zip(drives);
        let parts = parts.filter_map(|(half, drives)| Some((half, drives?)));
        let (subject, parts) = (self.subject.cloned(), parts.collect());
        let widget = help::widget_declaring_numbers(widget, help, subject, parts, numbers, M::info);
        self.outlines().wrap_as(
            id,
            state.enabled,
            state.invalid,
            crate::control_focus::Outline::Corners,
            widget,
            M::focused,
        )
    }

    /// A window on one range. `drives` is what Map Mode maps, in thirds: low, the slide and high. No hand
    /// takes it while it does (`live` false). `places` are its number boxes', low then high.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn span<'e, M: ControlMessage<Key> + 'e>(
        &self,
        control: Control<super::Span, Key>,
        size: iced::Size,
        live: bool,
        drives: [Option<qtable_engine::model::ControlRef>; 3],
        places: [iced::Rectangle; 2],
        on_change: impl Fn(super::span::Set) -> M + 'e,
        on_release: impl Fn(super::span::Set) -> M + 'e,
        on_grip: impl Fn(super::span::Grip) -> M + 'e,
        on_figure: impl Fn(usize) -> M + 'e,
    ) -> Element<'e, M> {
        let (id, help, state) = (control.id, control.identity.help, control.state);
        let widget = Canvas::new(
            self.theme.pixels,
            super::span::Hosted {
                focused: self.focus.has(id),
                shift: self.shift,
                live,
                control,
                theme: self.theme,
                on_change,
                on_release,
                on_grip,
                on_figure,
            },
        )
        .width(size.width)
        .height(size.height);
        let [low, _, high] = &drives;
        let numbers =
            help::DeclaredNumbers::new(super::span::NAMES, places, [low.clone(), high.clone()]);
        let parts = super::span::thirds(size).into_iter().zip(drives);
        let parts = parts.filter_map(|(third, drives)| Some((third, drives?)));
        let (subject, parts) = (self.subject.cloned(), parts.collect());
        let widget = help::widget_declaring_numbers(widget, help, subject, parts, numbers, M::info);
        self.outlines().wrap_as(
            id,
            state.enabled,
            state.invalid,
            crate::control_focus::Outline::Corners,
            widget,
            M::focused,
        )
    }

    /// One part of a colour: the field, or a strip. `drives` is what Map Mode maps, and where on it; no
    /// hand takes it while it does (`live` false).
    pub(crate) fn colour_picker<'e, M: ControlMessage<Key> + 'e>(
        &self,
        control: Control<super::colour::Picker, Key>,
        size: iced::Size,
        live: bool,
        drives: Vec<(iced::Rectangle, qtable_engine::model::ControlRef)>,
        on_pick: impl Fn(super::colour::Picked) -> M + 'e,
    ) -> Element<'e, M> {
        let (id, help, state) = (control.id, control.identity.help, control.state);
        let widget = Canvas::new(
            self.theme.pixels,
            super::colour::PickerHost {
                focused: self.focus.has(id),
                shift: self.shift,
                live,
                control,
                theme: self.theme,
                on_pick,
            },
        )
        .width(size.width)
        .height(size.height);
        let subject = self.subject.cloned();
        let widget = help::widget_declaring_parts(widget, help, subject, drives, M::info);
        let corners = crate::control_focus::Outline::Corners;
        self.outlines().wrap_as(
            id,
            state.enabled,
            state.invalid,
            corners,
            widget,
            M::focused,
        )
    }

    /// The chips of a palette, one control: which of them is selected is the caller's to keep.
    pub(crate) fn colour_chips<'e, M: ControlMessage<Key> + 'e>(
        &self,
        control: Control<super::colour::Chips, Key>,
        size: iced::Size,
        live: bool,
        drives: Vec<(iced::Rectangle, qtable_engine::model::ControlRef)>,
        on_chip: impl Fn(super::colour::Chipped) -> M + 'e,
    ) -> Element<'e, M> {
        let (id, help, state) = (control.id, control.identity.help, control.state);
        let widget = Canvas::new(
            self.theme.pixels,
            super::colour::ChipsHost {
                focused: self.focus.has(id),
                live,
                control,
                theme: self.theme,
                on_chip,
            },
        )
        .width(size.width)
        .height(size.height);
        let subject = self.subject.cloned();
        let widget = help::widget_declaring_parts(widget, help, subject, drives, M::info);
        // The chip that is selected draws the outline.
        let none = crate::control_focus::Outline::None;
        self.outlines()
            .wrap_as(id, state.enabled, state.invalid, none, widget, M::focused)
    }

    /// The colour as a bar, whose press publishes `on_press`. `drives` as for `colour_picker`.
    pub(crate) fn colour_bar<'e, M: ControlMessage<Key> + 'e>(
        &self,
        control: Control<super::colour::Bar, Key>,
        size: iced::Size,
        drives: Vec<(iced::Rectangle, qtable_engine::model::ControlRef)>,
        on_press: Option<M>,
    ) -> Element<'e, M> {
        let (id, help, state) = (control.id, control.identity.help, control.state);
        let widget = Canvas::new(
            self.theme.pixels,
            super::colour::BarHost {
                control,
                theme: self.theme,
                on_press,
            },
        )
        .width(size.width)
        .height(size.height);
        let subject = self.subject.cloned();
        let widget = help::widget_declaring_parts(widget, help, subject, drives, M::info);
        self.outlines()
            .wrap(id, state.enabled, state.invalid, widget, M::focused)
    }

    /// A rotary knob with its label above and value below. A vertical drag moves the held value
    /// relative to where it started: `on_change` carries each step, `on_release` the final value.
    pub(crate) fn dial<'e, M: ControlMessage<Key> + 'e>(
        &self,
        control: Control<super::Dial, Key>,
        on_change: impl Fn(f64) -> M + 'e,
        on_release: impl Fn(f64) -> M + 'e,
    ) -> Element<'e, M> {
        let role = control.role;
        let (id, help, state) = (control.id, control.identity.clone(), control.state);
        let widget = Canvas::new(
            self.theme.pixels,
            super::dial::Hosted {
                focused: self.focus.has(id),
                shift: self.shift,
                control,
                theme: self.theme,
                on_change,
                on_release,
            },
        )
        .width(role.width())
        .height(role.height().map_or(Length::Shrink, Length::Fixed));
        let widget = self.help(widget, help);
        self.outlines().wrap_as(
            id,
            state.enabled,
            state.invalid,
            crate::control_focus::Outline::Corners,
            widget,
            M::focused,
        )
    }

    /// A canvas kind that answers the pointer only: a left press publishes `on_press`, a right
    /// press `on_secondary` with the part of the kind under the pointer (`ControlKind::part_at`),
    /// and the control never takes keyboard focus or a focus outline. The strip's meter clears
    /// its dropped mark with the one and opens its popup with the other (a mark to look at, not
    /// a control to tab to).
    pub(crate) fn pointer_canvas<'e, K: ControlKind + 'e, M: ControlMessage<Key> + 'e>(
        &self,
        control: Control<K, Key>,
        on_press: M,
        on_secondary: impl Fn(Option<usize>) -> M + 'static,
    ) -> Element<'e, M> {
        let role = control.role;
        let help = control.identity.clone();
        let widget = Canvas::new(
            self.theme.pixels,
            Hosted {
                control,
                theme: self.theme,
                on_press: Some(on_press),
                on_secondary: Some(std::sync::Arc::new(on_secondary)),
            },
        )
        .width(role.width())
        .height(role.height().map_or(Length::Shrink, Length::Fixed));
        self.help(widget, help)
    }

    /// A canvas kind (Solo, a meter) as its own element. Without `on_press` it is a readout
    /// and takes no focus.
    pub(crate) fn canvas<'e, K: ControlKind + 'e, M: ControlMessage<Key> + 'e>(
        &self,
        control: Control<K, Key>,
        on_press: Option<M>,
    ) -> Element<'e, M> {
        let role = control.role;
        let (id, help, state) = (control.id, control.identity.clone(), control.state);
        let readout = on_press.is_none();
        let activation = on_press
            .clone()
            .filter(|_| control.kind.activates_on_enter());
        let widget = Canvas::new(
            self.theme.pixels,
            Hosted {
                control,
                theme: self.theme,
                on_press,
                on_secondary: None,
            },
        )
        .width(role.width())
        .height(role.height().map_or(Length::Shrink, Length::Fixed));
        let widget = self.help(widget, help);
        if readout {
            return widget;
        }
        if let Some(activate) = activation {
            self.wrap_enter(id, state, widget, activate)
        } else {
            self.outlines()
                .wrap(id, state.enabled, state.invalid, widget, M::focused)
        }
    }
}
