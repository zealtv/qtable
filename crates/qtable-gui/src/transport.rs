//! Control bar after Live 12's: tempo, meter and global quantisation at the
//! left, then the transport position with Play and Stop. File buttons stay at the
//! far left.
mod position;

use crate::control::drop_whole;
use crate::control::{Button, Dropdown, Face, Glyph, Number, ValueFormat};
use crate::control_focus::{ControlOwner, View};
use crate::drafts::{Control, ControlId};
use crate::info::Id;
use iced::widget::{Space, container, row, text};
use iced::{Alignment, Element, Font, Length};
use qtable_engine::model::{ControlRef, GlobalQuantisation, TransportControl};

use crate::{App, FileMessage, Message};

/// A menu entry; `Display` gives the label shown in the dropdown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct QuantChoice(pub GlobalQuantisation);

impl std::fmt::Display for QuantChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0.label())
    }
}

pub(super) fn view(app: &App) -> Element<'_, Message> {
    let controls = app.controls();
    let file = |name: &'static str, help: Id, message: FileMessage| {
        controls.button(
            Control::new(
                ControlId::action(View::ControlBar, name, ControlOwner::Song),
                help,
                Button {
                    face: Face::Text(name.to_owned()),
                    latched: false,
                },
            ),
            Message::Files(message),
        )
    };
    let transport = |name: &'static str,
                     help: Id,
                     drives: TransportControl,
                     glyph: Glyph,
                     lit: bool,
                     message: Message| {
        controls.button(
            Control::new(
                ControlId::action(View::ControlBar, name, ControlOwner::Song),
                help,
                Button {
                    face: Face::Glyph(glyph),
                    latched: false,
                },
            )
            .drives(ControlRef::Transport(drives))
            .lit(lit),
            message,
        )
    };
    let re_enable = controls.button(
        Control::new(
            ControlId::action(View::ControlBar, "re-enable-automation", ControlOwner::Song),
            Id::ReEnableAutomation,
            Button {
                face: Face::Text("Re-Enable Automation".into()),
                latched: false,
            },
        )
        .drives(ControlRef::Transport(TransportControl::ReEnableAutomation))
        .lit(any_overridden(app))
        .enabled(any_overridden(app)),
        Message::ReEnableAutomation(None),
    );
    // Draw Mode sits with the mapping switches, immediately left of Key, as in Live 12.
    let draw_mode = controls.button(
        Control::new(
            ControlId::action(View::ControlBar, "draw-mode", ControlOwner::Song),
            Id::DrawMode,
            Button {
                face: Face::Glyph(Glyph::Pencil),
                latched: true,
            },
        )
        .lit(app.clip_view.editor.draw.on),
        Message::ToggleDrawMode,
    );
    let gap = crate::style::detail::LABEL_GAP;
    let bar = drop_whole::bar(8.0)
        .leaving(Leaves::New as u8, file("New", Id::New, FileMessage::New))
        .leaving(
            Leaves::Open as u8,
            file("Open", Id::Open, FileMessage::Open),
        )
        .leaving(
            Leaves::Save as u8,
            file("Save", Id::Save, FileMessage::Save),
        )
        .leaving(
            Leaves::SaveAs as u8,
            file("Save As", Id::SaveAs, FileMessage::SaveAs),
        )
        .leaving(Leaves::Settings as u8, crate::settings_pane::button(app))
        .push(tempo_field(app))
        .leaving(Leaves::Signature as u8, signature_fields(app))
        .leaving(
            Leaves::Quantisation as u8,
            quantisation_field(app, View::ControlBar),
        )
        .push(position_readout(app))
        // Lit while the transport runs, in Live's ChosenPlay green.
        .push(transport(
            "Play",
            Id::Play,
            TransportControl::Play,
            Glyph::Play,
            app.snapshot.playing,
            Message::Play,
        ))
        .push(transport(
            "Stop",
            Id::Stop,
            TransportControl::Stop,
            Glyph::Stop,
            false,
            Message::Stop,
        ));
    // Lit, it has something to do and stays; unlit, it does nothing and may leave.
    let bar = if any_overridden(app) {
        bar.push(re_enable)
    } else {
        bar.leaving(Leaves::ReEnableAutomation as u8, re_enable)
    };
    bar.fill(0.0, Space::new().width(Length::Fill))
        .gap(gap)
        .leaving(Leaves::DrawMode as u8, draw_mode)
        .gap(gap)
        .leaving(
            Leaves::KeyMap as u8,
            crate::map_mode::switch(app, crate::map_mode::Mode::Key),
        )
        .gap(gap)
        .leaving(
            Leaves::MidiMap as u8,
            crate::map_mode::switch(app, crate::map_mode::Mode::Midi),
        )
        .gap(gap)
        .push(crate::remote::indicator(app))
        .gap(gap)
        .into()
}

/// The order the Control Bar's groups leave a window too narrow for all of them, first to
/// leave first (decided 2026-12-16): Live drops its right-hand items (Draw Mode, then the Key
/// and MIDI Map switches) before the rest, as a recording of Live 12 showed on 2026-11-02; the
/// file buttons, Re-Enable Automation while unlit, Quantization and the signature follow.
/// Tempo, the position, Play, Stop and the MIDI light never leave. Each that can leave keeps
/// another way in: B, Command-K, Command-M, Command-S, Command-Shift-S, Command-comma,
/// Command-N and Command-O; at the window's least width Quantization and the signature still fit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Leaves {
    DrawMode = 1,
    KeyMap,
    MidiMap,
    SaveAs,
    Settings,
    New,
    Open,
    Save,
    ReEnableAutomation,
    Quantisation,
    Signature,
}

/// Whether any argument is overridden: Re-Enable Automation lights and enables meanwhile.
pub(crate) fn any_overridden(app: &App) -> bool {
    crate::parameter_gesture::any_overridden(&app.snapshot.automation)
}

/// Tempo with two to four decimals, like Live's transport (a 2026-10-12 screenshot). `app.tempo_input` holds the shown text.
pub(crate) const TEMPO_FORMAT: ValueFormat = ValueFormat::Float;

pub(crate) fn tempo_field(app: &App) -> Element<'_, Message> {
    let key = crate::drafts::DraftKey::Tempo;
    app.controls().number(
        Control::new(
            ControlId::field(View::ControlBar, key),
            Id::Tempo,
            Number::new("BPM").chrome(),
        )
        .drives(ControlRef::Transport(TransportControl::Tempo))
        .nudge(crate::control::Nudge::continuous(0.01, f64::MAX, 1.0))
        .invalid(app.drafts.errors.contains_key(&key)),
        &app.tempo_input,
        Message::TempoChanged,
        Message::TempoSubmitted,
        None,
    )
}

pub(crate) fn signature_fields(app: &App) -> Element<'_, Message> {
    use crate::drafts::DraftKey::{SignatureDenominator, SignatureNumerator};
    row![
        signature_field(app, SignatureNumerator),
        text("/")
            .size(crate::style::detail::TEXT_SIZE)
            .color(app.theme.control_foreground),
        signature_field(app, SignatureDenominator),
    ]
    .align_y(Alignment::Center)
    .into()
}

fn signature_field(app: &App, key: crate::drafts::DraftKey) -> Element<'_, Message> {
    use crate::drafts::DraftKey::SignatureNumerator;
    let numerator = key == SignatureNumerator;
    let signature = app.snapshot.time_signature;
    let shown = if numerator {
        signature.numerator()
    } else {
        signature.denominator()
    }
    .to_string();
    let value = app.drafts.values.get(&key).unwrap_or(&shown);
    let number = Number::new("").chrome();
    let number = if numerator {
        number
    } else {
        number.adjust_text(step_denominator)
    };
    app.controls().number(
        Control::new(
            ControlId::field(View::ControlBar, key),
            if numerator {
                Id::SignatureNumerator
            } else {
                Id::SignatureDenominator
            },
            number,
        )
        .role(crate::control::SizeRole::TwoDigits)
        .nudge(crate::control::Nudge::integer(1.0, 99.0))
        .invalid(app.drafts.errors.contains_key(&key)),
        value,
        move |value| Message::SignatureChanged(key, value),
        Message::SignatureSubmitted(key),
        None,
    )
}

fn step_denominator(text: &str, up: bool, _: bool) -> Option<String> {
    let value = text.trim().parse::<f64>().ok().filter(|v| v.is_finite())?;
    let choices = qtable_engine::model::SCENE_SIGNATURE_DENOMINATORS;
    let next = if up {
        choices
            .into_iter()
            .find(|&d| f64::from(d) > value)
            .unwrap_or(16)
    } else {
        choices
            .into_iter()
            .rev()
            .find(|&d| f64::from(d) < value)
            .unwrap_or(1)
    };
    Some(next.to_string())
}

pub(crate) fn commit_signature(app: &mut App, key: crate::drafts::DraftKey) {
    use crate::drafts::DraftKey::{SignatureDenominator, SignatureNumerator};
    let Some(text) = app.drafts.values.get(&key) else {
        return;
    };
    let result = text
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .ok_or_else(|| "Time signature expects a number".to_owned())
        .and_then(|value| {
            app.engine.follow_transport();
            let signature = app.project().time_signature;
            let (n, d) = match key {
                SignatureNumerator => (
                    value.round().clamp(1.0, 99.0) as u16,
                    signature.denominator(),
                ),
                SignatureDenominator => {
                    let value = value.clamp(1.0, 16.0);
                    let d = qtable_engine::model::SCENE_SIGNATURE_DENOMINATORS
                        .into_iter()
                        .min_by(|a, b| {
                            (f64::from(*a) - value)
                                .abs()
                                .total_cmp(&(f64::from(*b) - value).abs())
                                .then_with(|| b.cmp(a))
                        })
                        .unwrap();
                    (signature.numerator(), d)
                }
                _ => unreachable!("a signature field"),
            };
            let signature =
                qtable_engine::model::TimeSignature::new(n, d).map_err(|e| e.to_string())?;
            crate::edit_actions::submit(
                app,
                qtable_engine::engine::Command::SetTimeSignature(signature),
            )
            .map_err(|e| e.to_string())
        });
    match result {
        Ok(_) => {
            app.drafts.forget(key);
            app.status.clear_transient();
            app.snapshot = app.engine.snapshot();
        }
        Err(error) => {
            app.drafts.errors.insert(key, error.clone());
            app.status.show_error(error);
        }
    }
}

pub(crate) fn quantisation_field(app: &App, view: View) -> Element<'_, Message> {
    let choices: Vec<QuantChoice> = GlobalQuantisation::CHOICES
        .iter()
        .copied()
        .map(QuantChoice)
        .collect();
    app.controls().dropdown(
        Control::new(
            ControlId::action(view, "global-quantisation", ControlOwner::Song),
            Id::GlobalQuantisation,
            Dropdown,
        )
        .drives(ControlRef::Transport(TransportControl::Quantisation)),
        choices,
        Some(QuantChoice(app.project().global_quantisation)),
        |choice| Message::GlobalQuantisation(choice.0),
    )
}
pub(crate) fn position_readout(app: &App) -> Element<'_, Message> {
    container(
        app.controls().number_readout(
            Control::new(
                ControlId::action(View::ControlBar, "position", ControlOwner::Song),
                Id::Position,
                Number::new("").chrome(),
            )
            .role(crate::control::SizeRole::Fill),
            &position::format_position(app.snapshot.current_beat.ticks(), app.snapshot.meter),
            Font::MONOSPACE,
            12,
        ),
    )
    .width(Length::Fixed(position::READOUT_WIDTH))
    .align_x(iced::alignment::Horizontal::Right)
    .into()
}

/// Commits the tempo draft through Enter's path.
pub(crate) fn commit_tempo(app: &mut crate::app::App) {
    let _ = crate::update::update(app, Message::TempoSubmitted);
    app.pending_field = None;
}

#[cfg(test)]
mod signature_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_menu_entry_is_a_valid_global_quantisation() {
        for value in GlobalQuantisation::CHOICES {
            assert!(value.validate().is_ok(), "{value:?}");
        }
    }

    #[test]
    fn the_control_bar_declares_every_transport_control_it_shows() {
        use qtable_engine::engine::Engine;
        let app = App::new(
            Engine::new(crate::files::new_project()).unwrap(),
            "120".into(),
            None,
        );
        let mut bar = view(&app);
        let declared =
            crate::control_focus::test_registry::declared(&mut bar, iced::Size::new(1600.0, 40.0));
        for control in [
            TransportControl::Play,
            TransportControl::Stop,
            TransportControl::Tempo,
            TransportControl::Quantisation,
            TransportControl::ReEnableAutomation,
        ] {
            let control = ControlRef::Transport(control);
            assert!(declared.contains(&control), "{control:?}");
            assert!(
                qtable_engine::model::describe_control(app.project(), &control).is_some(),
                "{control:?} describes"
            );
        }
        assert_eq!(declared.len(), 5, "{declared:?}");
    }

    #[test]
    fn draw_mode_sits_with_the_mapping_switches_immediately_left_of_key() {
        use crate::control_focus::ControlOwner;
        use crate::drafts::ControlId;
        use qtable_engine::engine::Engine;
        let app = App::new(
            Engine::new(crate::files::new_project()).unwrap(),
            "120".into(),
            None,
        );
        let mut bar = view(&app);
        let rectangles = crate::control_focus::test_registry::rectangles_in(
            &mut bar,
            iced::Size::new(1600.0, 40.0),
        );
        let at = |name: &'static str| {
            let wanted = ControlId::action(View::ControlBar, name, ControlOwner::Song);
            rectangles
                .iter()
                .find(|(id, _)| *id == wanted)
                .map(|(_, rectangle)| *rectangle)
                .unwrap_or_else(|| panic!("{name} is in the Control Bar"))
        };
        let (draw, key, midi) = (at("draw-mode"), at("key-map"), at("midi-map"));
        let (stop, re_enable) = (at("Stop"), at("re-enable-automation"));
        // Right-hand group: Draw Mode, Key, MIDI, in that order, on one row.
        assert!(draw.x + draw.width <= key.x && key.x + key.width <= midi.x);
        assert!(
            key.x - (draw.x + draw.width) < 12.0,
            "immediately left of Key"
        );
        // No longer between Stop and Re-Enable Automation.
        assert!(stop.x + stop.width <= re_enable.x);
        assert!(re_enable.x + re_enable.width < draw.x);
        assert!((draw.center_y() - key.center_y()).abs() < 1.0, "one row");
    }

    #[test]
    fn menu_labels_follow_lives_chooser() {
        let labels: Vec<String> = GlobalQuantisation::CHOICES
            .iter()
            .map(|&v| QuantChoice(v).to_string())
            .collect();
        assert_eq!(labels[0], "None");
        assert_eq!(labels[4], "1 Bar");
        assert_eq!(labels[2], "4 Bars");
        assert_eq!(labels[6], "1/2T");
    }
}
