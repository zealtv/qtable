//! Which messages a device acts on: a path field whose arrow lists what is passing, and a line under it
//! that says how much of that the path picks now (decided 2026-12-29). Every device that acts on some
//! of what passes has this one field, Messages, at the head of its rail.
//!
//! The list has each address with its latest arguments, the newest first as it opens. It then stands
//! still under the pointer while the arguments go on changing (`picker`, `follow`). It is plain data: the
//! caller reads what passed and says which of it is picked (`qtable_engine::model::Pick`).
use super::device_layout::labelled;
use super::help::HelpId;
use super::path_field::Prefix;
use super::picker::Extra;
use super::widgets::{ArrowMenu, ControlMessage, Controls};
use super::{Control, PathField, State};
use crate::control_focus::{ControlId, ControlKey};
use crate::style::detail::{DEVICE_LABELLED_ROW, NOTE_TEXT_SIZE};
use iced::widget::{column, container, text};
use iced::{Element, Length};

/// The most addresses the list offers: the newest.
const MOST: usize = 64;
/// The line under the field.
const LINE: f32 = 13.0;
/// How high the field stands, with its label over it and its line under it.
pub(crate) const HEIGHT: f32 = DEVICE_LABELLED_ROW + LINE;
/// What the field and its list say before anything has passed.
const NOTHING: &str = "Nothing yet";

/// An address that has passed, and its latest arguments as they are read.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Passing {
    pub address: String,
    pub arguments: String,
}

/// What a Messages field shows.
pub(crate) struct PickField<'a> {
    /// The path as it is stored, or as it is typed.
    pub path: &'a str,
    pub invalid: bool,
    pub enabled: bool,
    /// What has passed, the newest first.
    pub passing: &'a [Passing],
    /// How many of those addresses the path picks; None while it is no path yet.
    pub picked: Option<usize>,
    pub width: f32,
}

/// What it sends. `focus` puts the caret in the field, for a press beside its text.
pub(crate) struct On<M, Typed, Chosen> {
    pub typed: Typed,
    pub chosen: Chosen,
    pub submit: M,
    pub focus: M,
}

/// What the line under the field says.
fn line(picked: Option<usize>) -> String {
    match picked {
        None => String::new(),
        Some(0) => NOTHING.into(),
        Some(1) => "1 address".into(),
        Some(many) => format!("{many} addresses"),
    }
}

/// The list's rows; where nothing has passed, one that says so and can't be chosen.
fn rows(passing: &[Passing]) -> Vec<(String, Extra)> {
    if passing.is_empty() {
        let waiting = Extra {
            disabled: true,
            ..Extra::default()
        };
        return vec![(NOTHING.into(), waiting)];
    }
    let rows = passing.iter().take(MOST).map(|passing| {
        let note = (!passing.arguments.is_empty()).then(|| passing.arguments.clone().into());
        let extra = Extra {
            note,
            ..Extra::default()
        };
        (passing.address.clone(), extra)
    });
    rows.collect()
}

impl<Key: ControlKey> Controls<'_, Key> {
    pub(crate) fn pick_field<'e, M: ControlMessage<Key> + 'e>(
        &self,
        id: ControlId<Key>,
        help: Key::Help,
        shown: PickField<'_>,
        on: On<M, impl Fn(String) -> M + 'e, impl Fn(String) -> M + 'e>,
    ) -> Element<'e, M> {
        let kind = PathField {
            placeholder: "Everything",
            prefix: Prefix::default(),
            absolute: None,
            subject: None::<<Key::Help as HelpId>::Subject>,
            end_when_idle: true,
            flash: None,
        };
        let field = Control::new(id, help, kind)
            .enabled(shown.enabled)
            .invalid(shown.invalid);
        let menu = ArrowMenu {
            rows: rows(shown.passing),
            width: shown.width,
            on_choose: Box::new(on.chosen),
        };
        let field = self.path_with_menu(field, shown.path, on.typed, (on.submit, on.focus), menu);
        let state = State {
            enabled: shown.enabled,
            ..State::default()
        };
        let ink = if shown.enabled {
            self.theme.label_ink
        } else {
            self.theme.text_disabled
        };
        let line = text(line(shown.picked))
            .size(NOTE_TEXT_SIZE)
            .color(ink)
            .wrapping(text::Wrapping::None);
        let line = container(line).height(LINE).align_bottom(LINE).clip(true);
        container(column![labelled(*self, "Messages", state, field), line])
            .width(Length::Fixed(shown.width))
            .height(HEIGHT)
            .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn passing(address: &str, arguments: &str) -> Passing {
        Passing {
            address: address.into(),
            arguments: arguments.into(),
        }
    }

    #[test]
    fn the_line_says_how_many_addresses_the_path_picks() {
        for (picked, said) in [
            (None, ""),
            (Some(0), "Nothing yet"),
            (Some(1), "1 address"),
            (Some(2), "2 addresses"),
        ] {
            assert_eq!(line(picked), said);
        }
    }

    #[test]
    fn a_row_is_an_address_with_its_latest_arguments_beside_it() {
        let rows = rows(&[passing("/pad/xy", "0.42 0.71"), passing("/go", "")]);
        let notes: Vec<_> = rows
            .iter()
            .map(|(address, extra)| (address.as_str(), extra.note.as_deref(), extra.disabled))
            .collect();
        assert_eq!(
            notes,
            [("/pad/xy", Some("0.42 0.71"), false), ("/go", None, false)]
        );
    }

    #[test]
    fn an_empty_list_says_so_and_a_long_one_keeps_the_newest() {
        let waiting = rows(&[]);
        assert_eq!(waiting[0].0, "Nothing yet");
        assert!(waiting.len() == 1 && waiting[0].1.disabled);
        let many: Vec<_> = (0..MOST + 9)
            .map(|n| passing(&format!("/{n}"), ""))
            .collect();
        let rows = rows(&many);
        assert_eq!((rows.len(), rows[0].0.as_str()), (MOST, "/0"));
    }
}
