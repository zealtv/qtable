//! A toggle that says what it sends, with two faces (decided 2026-12-23).
//!
//! The **key** holds a state: a dark key with a lamp, the word Off or On, and the value it sends,
//! lit in the accent when on. The **switch** holds none: a grey pair of values, one of them raised,
//! for a value that something else sends later. It never takes the accent, so it doesn't read as a
//! state.
use super::help::{self, Identity};
use super::kinds::Toggle;
use super::measure::{Face, width_kept};
use super::widgets::{ControlMessage, Controls, Looks, toggle_style};
use super::{Control, ControlKind, Interaction, Look, SizeRole, State, Theme};
use crate::control_focus::ControlKey;
use crate::style::VALUE_FONT;
use crate::style::detail::{CONTROL_GAP, CONTROL_HEIGHT, HEADING_TEXT_SIZE, TEXT_SIZE};
use iced::widget::{Space, button, column, container, mouse_area, opaque, row, text};
use iced::{Border, Element, Length, Rectangle, alignment};

/// What a key shows below its name. Each part can be left out on its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Parts {
    pub lamp: bool,
    pub word: bool,
    pub value: bool,
}

impl Parts {
    /// All three: the state reads without colour, and the value it sends stands on the key.
    pub(crate) const FULL: Self = Self {
        lamp: true,
        word: true,
        value: true,
    };
    /// The word alone: the plainer key, kept for comparison.
    #[cfg(any(test, feature = "dev-hooks"))]
    pub(crate) const PLAIN: Self = Self {
        lamp: false,
        word: true,
        value: false,
    };
}

/// The parts every key shows: the one place to change.
const PARTS: Parts = Parts::FULL;

/// `PARTS`, or the plainer key while `QTABLE_CAPTURE_PLAIN_KEYS` is set, to compare the two.
pub(crate) fn parts() -> Parts {
    #[cfg(any(test, feature = "dev-hooks"))]
    {
        static PLAIN: std::sync::LazyLock<bool> =
            std::sync::LazyLock::new(|| std::env::var_os("QTABLE_CAPTURE_PLAIN_KEYS").is_some());
        if *PLAIN {
            return Parts::PLAIN;
        }
    }
    PARTS
}

/// The side of the lamp, a box that fills when the key is on.
const LAMP: f32 = 10.0;
/// The room inside a key's edge.
const PADDING: f32 = 5.0;

/// The latched key. Its colours are the Toggle's.
pub(crate) struct ToggleKey {
    /// The word beside the lamp: Off or On, or the name of an argument that has no other label.
    pub word: String,
    /// The value it sends now.
    pub value: String,
    pub parts: Parts,
    /// The height at its top left free for a name laid over it, which Map Mode's colour leaves
    /// clear too; 0 for a key in a row of controls.
    pub name_room: f32,
}

impl ControlKind for ToggleKey {
    fn look(&self, theme: &Theme, state: State, interaction: Interaction) -> Look {
        let label = String::new();
        Toggle { label }.look(theme, state, interaction)
    }

    fn role(&self) -> SizeRole {
        SizeRole::Fill
    }
}

/// A latched key with room for its own explanation: its name with the lamp and Off or On, and under them
/// what a press does. Its colours are the Toggle's.
pub(crate) struct NamedKey {
    pub name: &'static str,
    /// What a press does now, in small text.
    pub does: std::borrow::Cow<'static, str>,
}

impl ControlKind for NamedKey {
    fn look(&self, theme: &Theme, state: State, interaction: Interaction) -> Look {
        let label = String::new();
        Toggle { label }.look(theme, state, interaction)
    }

    fn role(&self) -> SizeRole {
        SizeRole::Fill
    }
}

/// A pair of values with one chosen, for an argument that only sets what is sent later.
pub(crate) struct ToggleSwitch {
    /// The values it can send, the low one first.
    pub values: [String; 2],
    /// Whether the second is chosen.
    pub high: bool,
}

/// The switch's size in a row of controls.
pub(crate) const SWITCH_WIDTH: f32 = 53.0;

impl ControlKind for ToggleSwitch {
    /// The well, whatever is chosen: a switch is never lit.
    fn look(&self, theme: &Theme, state: State, interaction: Interaction) -> Look {
        let hovered = state.enabled && interaction == Interaction::Hovered;
        Look {
            fill: theme.control_background,
            ink: theme.text_disabled,
            frame: if hovered {
                theme.control_foreground
            } else {
                theme.control_contrast_frame
            },
            accent: theme.pad_background,
        }
    }

    fn role(&self) -> SizeRole {
        SizeRole::Fixed {
            width: SWITCH_WIDTH,
            height: CONTROL_HEIGHT,
        }
    }
}

/// A box of `side` that fills when `on`.
fn lamp<'e, M: 'e>(
    pixels: super::pixels::Pixels,
    on: bool,
    ink: iced::Color,
    side: f32,
) -> Element<'e, M> {
    container(Space::new())
        .width(side)
        .height(side)
        .style(move |_| container::Style {
            background: on.then(|| ink.into()),
            border: Border {
                color: ink,
                width: pixels.line(1.0),
                ..Default::default()
            },
            ..Default::default()
        })
        .into()
}

impl<Key: ControlKey> Controls<'_, Key> {
    /// A key: a press or Return flips it.
    pub(crate) fn toggle_key<'e, M: ControlMessage<Key> + 'e>(
        &self,
        control: Control<ToggleKey, Key>,
        on_press: M,
    ) -> Element<'e, M> {
        let theme = self.theme;
        let looks = Looks::of(&control.kind, &theme, control.state);
        let on = control.state.lit != super::Lit::Off;
        let ToggleKey {
            word,
            value,
            parts,
            name_room,
        } = control.kind;
        let ink = looks.idle.ink;
        let lamp = parts.lamp.then(|| lamp(theme.pixels, on, ink, LAMP));
        // The word takes what the value leaves, and is cut there.
        let word = container(
            text(if parts.word { word } else { String::new() })
                .size(TEXT_SIZE)
                .wrapping(text::Wrapping::None),
        )
        .width(Length::Fill)
        .clip(true);
        let value = parts.value.then(|| {
            text(value)
                .size(TEXT_SIZE)
                .font(VALUE_FONT)
                .wrapping(text::Wrapping::None)
        });
        let foot = row![]
            .push(lamp)
            .push(word)
            .push(value)
            .spacing(CONTROL_GAP)
            .align_y(iced::Alignment::Center);
        let foot = container(foot)
            .height(CONTROL_HEIGHT)
            .align_y(alignment::Vertical::Center);
        let (width, height) = (
            control.role.width(),
            control.role.height().unwrap_or(CONTROL_HEIGHT),
        );
        let radius = if name_room > 0.0 {
            crate::style::detail::CORNER_CELL
        } else {
            0.0
        };
        let mut widget = button(column![Space::new().height(Length::Fill), foot])
            .width(width)
            .height(height)
            .padding(iced::Padding::ZERO.horizontal(PADDING))
            .style(move |_, status| {
                let look = looks.for_button(status);
                button::Style {
                    background: Some(look.fill.into()),
                    text_color: look.ink,
                    border: Border {
                        color: look.frame,
                        width: theme.pixels.line(1.0),
                        radius: radius.into(),
                    },
                    ..Default::default()
                }
            });
        if control.state.enabled {
            widget = widget.on_press(on_press.clone());
        }
        let subject = self.subject.cloned();
        let widget = match control.role {
            SizeRole::Fixed { width, height } if name_room > 0.0 => {
                let below = Rectangle {
                    x: 0.0,
                    y: name_room,
                    width,
                    height: height - name_room,
                };
                help::widget_declaring(widget, control.identity, subject, below, M::info)
            }
            _ => help::widget_with(widget, control.identity, subject, M::info),
        };
        self.wrap_enter(control.id, control.state, widget, on_press)
    }

    /// A named key: a press or Return flips it.
    pub(crate) fn named_key<'e, M: ControlMessage<Key> + 'e>(
        &self,
        control: Control<NamedKey, Key>,
        on_press: M,
    ) -> Element<'e, M> {
        const NAME_ROW: f32 = 14.0;
        let looks = Looks::of(&control.kind, &self.theme, control.state);
        let on = control.state.lit != super::Lit::Off;
        let ink = looks.idle.ink;
        let words =
            |words: &'static str| (text(words).size(TEXT_SIZE)).wrapping(text::Wrapping::None);
        let does = text(control.kind.does)
            .size(HEADING_TEXT_SIZE)
            .color(if on || control.state.inactive {
                ink
            } else {
                self.theme.path_parent
            })
            .wrapping(text::Wrapping::None);
        let name = row![
            words(control.kind.name),
            Space::new().width(Length::Fill),
            lamp(self.theme.pixels, on, ink, LAMP - 1.0),
            words(if on { "On" } else { "Off" }),
        ]
        .spacing(CONTROL_GAP)
        .height(NAME_ROW)
        .align_y(iced::Alignment::Center);
        let mut widget = button(column![name, does].spacing(2))
            .width(control.role.width())
            .height(control.role.height().unwrap_or(CONTROL_HEIGHT))
            .padding([5, 6])
            .style(toggle_style(looks));
        if control.state.enabled {
            widget = widget.on_press(on_press.clone());
        }
        let widget = help::widget_with(widget, control.identity, self.subject.cloned(), M::info);
        self.wrap_enter(control.id, control.state, widget, on_press)
    }

    /// A switch: a press on a value chooses it, and on the chosen one does nothing; Return takes
    /// the other. `choose` holds the message of each value.
    pub(crate) fn toggle_switch<'e, M: ControlMessage<Key> + 'e>(
        &self,
        control: Control<ToggleSwitch, Key>,
        choose: [M; 2],
    ) -> Element<'e, M> {
        let theme = self.theme;
        let look = control.kind.look(&theme, control.state, Interaction::Idle);
        let ToggleSwitch { values, high } = control.kind;
        let raised = control.state.enabled && !control.state.inactive;
        // Words are set a little smaller, so that `false` and `true` stand side by side.
        let words = values.iter().any(|v| v.chars().any(char::is_alphabetic));
        let size = if words { 10.5 } else { TEXT_SIZE as f32 };
        let face = Face {
            font: VALUE_FONT,
            ..Face::canvas(size)
        };
        let widths = values.each_ref().map(|v| width_kept(v, face).ceil());
        let spare = (SWITCH_WIDTH - 2.0 - widths[0] - widths[1]).max(0.0) / 2.0;
        // Two values of about one width halve the switch; otherwise each keeps its own.
        let even = (widths[0] - widths[1]).abs() < spare;
        let mut halves = row![];
        for (index, value) in values.into_iter().enumerate() {
            let chosen = (index == 1) == high;
            let ink = match (chosen, raised) {
                (true, true) => theme.pad_foreground,
                (true, false) => theme.control_foreground,
                (false, _) => look.ink,
            };
            let label = text(value)
                .size(size)
                .font(if chosen {
                    VALUE_FONT
                } else {
                    iced::Font::DEFAULT
                })
                .color(ink)
                .wrapping(text::Wrapping::None);
            let light = (chosen && raised).then_some(theme.pad_light);
            let fill = (chosen && raised).then_some(theme.pad_background);
            let line = container(
                Space::new()
                    .width(Length::Fill)
                    .height(theme.pixels.line(1.0)),
            )
            .style(move |_| container::Style {
                background: light.map(Into::into),
                ..Default::default()
            });
            let half = container(column![
                line,
                container(label)
                    .center_x(Length::Fill)
                    .center_y(Length::Fill)
            ])
            .width(if even {
                Length::FillPortion(1)
            } else {
                Length::Fixed(widths[index] + spare)
            })
            .height(Length::Fill)
            .style(move |_| container::Style {
                background: fill.map(Into::into),
                border: Border::default().rounded(crate::style::detail::CORNER_CONTROL),
                ..Default::default()
            });
            // The chosen value still takes the press, so a click there selects the switch.
            let half: Element<'e, M> = if chosen || !control.state.enabled {
                opaque(half)
            } else {
                mouse_area(half).on_press(choose[index].clone()).into()
            };
            halves = halves.push(half);
        }
        let well = container(halves)
            .width(control.role.width())
            .height(control.role.height().unwrap_or(CONTROL_HEIGHT))
            .padding(theme.pixels.line(1.0))
            .style(move |_| container::Style {
                background: Some(look.fill.into()),
                border: Border {
                    color: look.frame,
                    width: theme.pixels.line(1.0),
                    ..Default::default()
                },
                ..Default::default()
            });
        let identity: Identity<Key::Help> = control.identity;
        let widget = help::widget_with(well, identity, self.subject.cloned(), M::info);
        let [low, up] = choose;
        let other = if high { low } else { up };
        self.wrap_enter(control.id, control.state, widget, other)
    }
}

#[cfg(test)]
mod tests;
