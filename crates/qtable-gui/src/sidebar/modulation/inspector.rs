//! The selected modulation, pinned under the Mod tab's list: the control in full, the source, then Depth, Curve,
//! Polarity and On, which are the LFO's own controls for that row (`lfo_face::Settings`).
use super::lines::Key;
use super::{Action, msg};
use crate::app::App;
use crate::control::measure::{Face as Measured, fit_middle};
use crate::control::rule::{Axis, Level, rule};
use crate::control::{Button, Face, SizeRole, State as ControlState, viewport};
use crate::control_focus::{ControlOwner, View};
use crate::device_chain::lfo_face::{self, Settings};
use crate::drafts::{Control, ControlId};
use crate::info::Id;
use crate::messages::Message;
use crate::modulation_names::{self as names, stuck};
use crate::style::detail::{self, heading, pair};
use iced::widget::{column, container, responsive, row, scrollable, text};
use iced::{Alignment, Element, Length};
use qtable_engine::model::{Device, DeviceId, ModulationRow, Track};

pub(super) const ADDS: &str = "Double-click or Return adds it.";
/// The × at the title strip's right end.
const REMOVE_WIDTH: f32 = 18.0;

pub(super) fn view(app: &App, height: f32) -> Element<'_, Message> {
    container(responsive(move |size| {
        viewport::scrolled(app.theme.pixels, body(app, size.width), |shown| {
            scrollable(shown)
                .direction(scrollable::Direction::Vertical(detail::overlay_scrollbar()))
                .width(Length::Fill)
                .height(Length::Fill)
        })
    }))
    .width(Length::Fill)
    .height(height)
    .clip(true)
    .into()
}

fn selected(app: &App) -> Option<(&Track, &Device, &ModulationRow)> {
    let Key::Join(device, id) = app.sidebar.modulation.row.as_ref()? else {
        return None;
    };
    let (track, device) = app.project().device(*device)?;
    let mut rows = device.kind.modulation().iter();
    Some((track, device, rows.find(|row| row.id == *id)?))
}

fn body(app: &App, width: f32) -> Element<'_, Message> {
    let theme = app.theme;
    let found = selected(app).and_then(|(track, device, row)| {
        let of = (device.id, row.id);
        let settings = Settings::of(app, of, View::Modulation, |action| {
            msg(Action::Setting(action))
        })?;
        Some((track, device, row, settings))
    });
    let Some((track, device, row, settings)) = found else {
        // A click on a row to add only selects it: here is what does add it.
        let says = match app.sidebar.modulation.row {
            Some(Key::Add { .. } | Key::New(_) | Key::All { .. }) => ADDS,
            _ => "Select a modulation to edit it.",
        };
        let says = text(says).size(detail::TEXT_SIZE);
        return container(says.color(theme.label_ink))
            .padding(detail::MAPPING_INSPECTOR_INSET)
            .width(Length::Fill)
            .into();
    };
    let project = app.project();
    let named = names::with_its_track(project, &row.target);
    let mut source = names::in_set(project)
        .remove(&device.id)
        .unwrap_or_default();
    // Its name may begin with its track already.
    if !source.starts_with(&format!("{} \u{b7} ", track.name)) {
        source = format!("{source} on {}", track.name);
    }
    if let Some(wave) = lfo_face::wave(app, device.id) {
        source = format!("{source} \u{b7} {wave}");
    }
    let says = |words: String, ink| {
        (text(words).size(detail::TEXT_SIZE).color(ink)).wrapping(text::Wrapping::WordOrGlyph)
    };
    let ink = theme.control_foreground;
    let mut details =
        column![says(named.full, ink), says(source, ink)].spacing(detail::DEVICE_ROW_GAP);
    if let Some(why) = stuck(project, row) {
        details = details.push(says(why.to_owned(), theme.label_ink));
    }
    let labelled = |label: &'static str, control| {
        app.controls()
            .labelled(label, ControlState::default(), control)
    };
    // On has no label: it stands level with the switch, under that one's.
    let last = row![
        container(labelled("Polarity", settings.polarity())).width(Length::Fill),
        container(settings.on()).width(Length::Fill),
    ]
    .spacing(detail::CONTROL_GAP)
    .align_y(Alignment::End);
    let details = details
        .push(container(rule(&theme, Axis::Horizontal, Level::Group)).padding([2, 0]))
        .push(pair(
            labelled("Depth", settings.depth()),
            labelled("Curve", settings.curve()),
        ))
        .push(last);
    column![
        title(app, width, &named.short, (device.id, row.id)),
        container(details)
            .padding(detail::MAPPING_INSPECTOR_INSET)
            .width(Length::Fill)
    ]
    .into()
}

/// The control's name, with the × that removes the modulation.
fn title<'a>(
    app: &'a App,
    width: f32,
    name: &str,
    (device, row): (DeviceId, u32),
) -> Element<'a, Message> {
    let theme = app.theme;
    let remove = app.controls().button(
        Control::new(
            ControlId::action(View::Modulation, "remove", ControlOwner::Song),
            Id::ModulationRemove,
            Button {
                face: Face::Text("\u{d7}".into()),
                latched: false,
            },
        )
        .role(SizeRole::Fixed {
            width: REMOVE_WIDTH,
            height: detail::COLUMN_TAB_HEIGHT,
        }),
        msg(Action::Remove(device, row)),
    );
    let inset = detail::MAPPING_INSPECTOR_INSET;
    let room = width - 2.0 * inset - REMOVE_WIDTH - detail::CONTROL_GAP;
    let face = Measured {
        font: detail::HEADING_FONT,
        ..Measured::canvas(detail::HEADER_SIZE as f32)
    };
    let name = heading(fit_middle(name, room, face)).color(theme.control_foreground);
    let name = container(name.wrapping(text::Wrapping::None)).width(Length::Fill);
    container(row![name, remove].align_y(Alignment::Center))
        .padding(iced::Padding::ZERO.left(inset).right(inset / 2.0))
        .height(detail::MAPPING_STRIP_HEIGHT)
        .width(Length::Fill)
        .align_y(Alignment::Center)
        .style(move |_| container::Style {
            background: Some(theme.device_title_background.into()),
            ..Default::default()
        })
        .into()
}
