//! The Settings pane's MIDI tab (Live's Link, Tempo & MIDI): the input ports table, with
//! per-machine Remote only and no MIDI Track or Sync columns, and the top-right MIDI In indicator.
use super::{Action, State};
use crate::control::{self, State as ControlState};
use crate::info::Id;
use crate::{App, Message};
use iced::widget::tooltip::Position;
use iced::widget::{button, column, container, row, scrollable, text};
use iced::{Alignment, Element, Length};

/// A port's Remote switch: a boxed toggle that keeps its plate on the pane's ground. A saved
/// port that is not connected shows a lit switch in the inactive grey (on, but not live), and
/// still takes a press, so its setting can be changed offline.
fn switch<'a>(
    app: &App,
    label: &'static str,
    lit: bool,
    connected: bool,
    action: Message,
) -> Element<'a, Message> {
    let looks = switch_looks(&app.theme, label, lit, connected);
    button(control::widgets::toggle_label(label, false))
        .width(Length::Fill)
        .height(crate::style::detail::CONTROL_HEIGHT)
        .padding([2, 4])
        .style(control::widgets::toggle_style(looks))
        .on_press(action)
        .into()
}

/// The look of a port's Remote switch: lit when Remote is on, grey when the port is not connected.
pub(crate) fn switch_looks(
    theme: &control::Theme,
    label: &str,
    lit: bool,
    connected: bool,
) -> control::widgets::Looks {
    let kind = control::Toggle {
        label: label.to_owned(),
    };
    control::widgets::Looks::of(
        &kind,
        theme,
        ControlState {
            lit: if lit {
                control::Lit::On
            } else {
                control::Lit::Off
            },
            inactive: !connected,
            ..Default::default()
        },
    )
}

/// The MIDI In indicator: a bare flashing square, as in Live's top right. The Info View names it.
pub(crate) fn indicator(app: &App) -> Element<'_, Message> {
    use crate::control::help::Help;
    control::ActivityDot {
        level: app.remote.activity_level(),
        ink: app.theme.orange_vu_meter,
    }
    .view(&app.theme)
    .info(Id::MidiInIndicator, Message::Info)
}

/// Include saved, disconnected ports so their Remote setting can be changed offline.
fn rows(state: &State) -> Vec<(String, bool, bool)> {
    let mut rows: Vec<_> = state
        .ports
        .ports
        .iter()
        .map(|port| {
            (
                port.name.clone(),
                state
                    .settings
                    .midi
                    .remote
                    .get(&port.name)
                    .copied()
                    .unwrap_or(false),
                true,
            )
        })
        .collect();
    rows.extend(
        state
            .settings
            .midi
            .remote
            .iter()
            .filter(|(name, _)| !state.ports.ports.iter().any(|port| port.name == **name))
            .map(|(name, enabled)| (name.clone(), *enabled, false)),
    );
    rows.sort_by(|a, b| a.0.cmp(&b.0));
    rows
}

/// The MIDI tab: every input port with its Remote switch, saved for this computer.
pub(crate) fn tab(app: &App) -> Element<'_, Message> {
    let controls = app.controls();
    let remote_width = crate::style::detail::SETTINGS_REMOTE_WIDTH;
    let entries = rows(&app.remote);
    let mut ports = column![row![
        controls
            .readout("Input Ports", ControlState::default())
            .width(Length::Fill),
        container(controls.readout("Remote", ControlState::default())).width(remote_width)
    ]]
    .spacing(crate::style::detail::LABEL_GAP);
    if entries.is_empty() {
        ports = ports.push(controls.readout("No MIDI input ports", ControlState::default()));
    }
    for (name, enabled, available) in entries {
        let label = if available {
            name.clone()
        } else {
            format!("{name} (disconnected)")
        };
        ports = ports.push(
            row![
                container(
                    controls
                        .readout(
                            label,
                            ControlState {
                                enabled: available,
                                ..Default::default()
                            }
                        )
                        .wrapping(text::Wrapping::None)
                )
                .width(Length::Fill)
                .clip(true),
                container(control::tooltip(
                    &app.theme,
                    switch(
                        app,
                        if enabled { "On" } else { "Off" },
                        enabled,
                        available,
                        Message::Remote(Action::SetRemote(name, !enabled))
                    ),
                    "Enable this input for remote control; saved on this computer",
                    Position::Bottom
                ))
                .width(remote_width),
            ]
            .align_y(Alignment::Center),
        );
    }
    crate::control::viewport::scrolled(app.theme.pixels, ports, |shown| {
        scrollable(shown)
            .height(Length::Fill)
            .direction(scrollable::Direction::Vertical(
                crate::style::detail::column_scrollbar(),
            ))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use qtable_remote::{Port, PortSnapshot};
    #[test]
    fn unplugged_preferences_remain_visible_and_hotplug_has_no_duplicate_row() {
        let mut state = State::default();
        state.settings.midi.remote.insert("Keys".into(), true);
        assert_eq!(rows(&state), vec![("Keys".into(), true, false)]);
        state.ports = PortSnapshot {
            ports: vec![Port {
                id: "new-id".into(),
                name: "Keys".into(),
                remote: true,
                connected: true,
                error: None,
            }],
            error: None,
        };
        assert_eq!(rows(&state), vec![("Keys".into(), true, true)]);
    }
}
