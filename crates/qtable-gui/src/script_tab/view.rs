//! The tab's two parts: the text, and the buttons that stand at the right of the tabs.
use super::{Action, Page, State};
use crate::control::tall_text::{Press, tall_text};
use crate::control::{Button, Control, Face, SizeRole};
use crate::control_focus::{ControlOwner, View};
use crate::drafts::{ControlId, Controls};
use crate::info::{Here, Id};
use crate::inspector::Message;
use crate::style::detail;
use iced::keyboard::{Key, Modifiers, key::Named};
use iced::widget::{Space, container, row};
use iced::{Element, Length};
use qtable_engine::model::{ClipId, Project, TrackId};

/// What an empty page shows: that a row goes here, and one to go by. The row alone was taken for a script.
pub(super) const PLACEHOLDER: &str = "Type a row, such as x... x... x... x...   /kick 1";
/// The text's widget, which the keyboard is given to.
pub(crate) const TEXT: &str = "script-text";
pub(super) const APPLY: &str = "script-apply";
const APPLY_WIDTH: f32 = 53.0;
pub(super) const ADD: &str = "script-add-controls";
const ADD_WIDTH: f32 = 84.0;
pub(super) const HIGHLIGHT: &str = "script-highlight";
const HIGHLIGHT_WIDTH: f32 = 68.0;

/// The pages as the clip editor is given them.
#[derive(Clone, Copy)]
pub(crate) struct Shown<'a> {
    pub(crate) state: &'a State,
    /// A menu or a pane is open over the window and has its keys.
    pub(crate) covered: bool,
    /// The half of a blink in which a launched clip is lit.
    pub(crate) blink_on: bool,
    /// Whether a text is lit as it plays.
    pub(crate) highlight: bool,
    /// Whether the Info View is open, to tell a word in.
    pub(crate) told: bool,
}

/// The clip's text, filling what it is given.
pub(crate) fn body<'a>(
    controls: &Controls<'_>,
    here: Option<Here<'a>>,
    scripts: Shown<'a>,
    clip: ClipId,
) -> Element<'a, Message> {
    let theme = controls.theme();
    let Some(page) = scripts.state.page(clip) else {
        // Until the message that showed the tab is done.
        return Space::new().width(Length::Fill).height(Length::Fill).into();
    };
    let said = move |action| Message::Script(clip, action);
    let changed = page.changed.of(page);
    let lights = &scripts.state.lights;
    let inks = super::colour::inks(&theme, super::mistakes::is_lua(&changed.text));
    let mut text = tall_text(theme, &page.text)
        .id(TEXT)
        .of(clip.0)
        .placeholder(PLACEHOLDER)
        .colour(super::colour::colour, inks)
        .edge(changed.edge)
        .marks(super::mistakes::marks(&theme, page, &changed))
        .lit(lights.lit(&theme, &changed))
        .completing(super::names::of(here, controls, &page.text))
        .quiet(scripts.covered)
        .on_change(said(Action::Changed))
        .on_take(said(Action::Taken))
        .on_menu(move |at, letter| said(Action::Menu(at, letter)))
        .on_key(move |press| asked(press).map(said));
    if scripts.told {
        text = text.on_point(move |source, at| Message::Info(super::told::hover(clip, source, at)));
    }
    text.into()
}

/// What a press does here that it does in no other text.
fn asked(press: Press<'_>) -> Option<Action> {
    // Where ? is typed differs between keyboards, and Shift goes with it on most.
    if !press.repeat
        && press.types == Some('?')
        && press.modifiers.difference(Modifiers::SHIFT) == Modifiers::COMMAND
    {
        return Some(Action::Reference(None));
    }
    if press.repeat || press.modifiers != Modifiers::COMMAND {
        return None;
    }
    match press.key {
        Key::Named(Named::Enter) => Some(Action::Apply),
        _ => (press.latin == Some('/')).then_some(Action::Comment),
    }
}

/// The buttons at the right end of the tabs' row.
pub(crate) fn tools<'a>(
    controls: &Controls<'_>,
    project: &Project,
    (track, slot): (TrackId, usize),
    scripts: Shown<'_>,
    clip: ClipId,
) -> Element<'a, Message> {
    let (theme, page) = (controls.theme(), scripts.state.page(clip));
    let button = |name, help, face: &str, width, enabled, action| {
        let id = ControlId::action(View::Clip, name, ControlOwner::ClipSlot(track, slot));
        let button = Button {
            face: Face::Text(face.to_owned()),
            latched: false,
        };
        let size = SizeRole::Fixed {
            width,
            height: detail::CONTROL_HEIGHT,
        };
        let control = Control::new(id, help, button).role(size).enabled(enabled);
        controls.button(control, Message::Script(clip, action))
    };
    let highlight = Control::new(
        ControlId::action(View::Clip, HIGHLIGHT, ControlOwner::ClipSlot(track, slot)),
        Id::ScriptHighlight,
        Button {
            face: Face::Text("Highlight".into()),
            latched: true,
        },
    )
    .role(SizeRole::Fixed {
        width: HIGHLIGHT_WIDTH,
        height: detail::CONTROL_HEIGHT,
    })
    .lit(scripts.highlight);
    let highlight = controls.button(highlight, Message::Script(clip, Action::Highlight));
    let lacks = page.is_some_and(|page| {
        super::controls::any_missing(project, track, &page.changed.of(page).controls)
    });
    let add = button(
        ADD,
        Id::ScriptAddControls,
        "Add controls",
        ADD_WIDTH,
        lacks,
        Action::AddControls,
    );
    let applies = page.is_some_and(Page::applies);
    let apply = button(
        APPLY,
        Id::ScriptApply,
        "Apply",
        APPLY_WIDTH,
        applies,
        Action::Apply,
    );
    let waits = page.and_then(Page::sounding).is_some();
    let apply = iced::widget::stack![apply].push((waits && scripts.blink_on).then(|| {
        let frame = iced::Border {
            color: theme.edit_ink,
            width: theme.pixels.line(1.0),
            radius: detail::CORNER_CONTROL.into(),
        };
        container(Space::new())
            .width(APPLY_WIDTH)
            .height(detail::CONTROL_HEIGHT)
            .style(move |_| container::Style::default().border(frame))
    }));
    row![Space::new().width(Length::Fill), highlight, add, apply]
        .spacing(detail::CONTROL_GAP)
        .height(detail::HEADER_HEIGHT)
        .align_y(iced::alignment::Vertical::Center)
        .into()
}
