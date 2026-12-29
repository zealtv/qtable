//! One bottom area for every clip-editor tab: the tab's lane tools, then the selected
//! hit/point inspector (or content summary). Events and Overview use the same inspector slot.
//! Event paths belong to the Surface device; clip region fields live in the clip box.
use crate::control::drop_whole;
use crate::control::path_readout::Short;
use crate::inspector::Message;
use crate::inspector::event_editor::ClipKey;
use crate::inspector::event_strip::Fields;
use crate::inspector::lane_view::{Choice, EditorTab, chooser, region};
use crate::parameter_gesture::Effective;
use crate::style::detail;
use iced::widget::{Space, column, container, stack};
use iced::{Element, Length};
use qtable_engine::model::Project;

pub(super) fn view<'a>(
    project: &'a Project,
    key: ClipKey,
    revision: u64,
    (choice, live, message, line): (
        &Choice,
        Option<Effective>,
        Option<&qtable_engine::model::MessageKey>,
        Option<&crate::inspector::message_line::Line>,
    ),
    fields: &Fields<'a>,
    inspector: Element<'static, Message>,
) -> Element<'a, Message> {
    let mut bottom: iced::widget::Column<'a, Message> = column![];
    if choice.tab != EditorTab::Envelopes {
        // Events and Overview: the message line (the Message field, or the selected lane's
        // message read out) holds the tools row Envelopes gives its choosers and its read-out.
        bottom = bottom.push(inset(crate::inspector::message_field::bar(
            project, key, fields, line, message,
        )));
    }
    if choice.tab == EditorTab::Envelopes {
        let [device, control] = chooser::faces(
            project,
            &fields.controls,
            (key.track, key.slot),
            (choice, live),
        );
        // A narrow Detail View drops whole groups rather than scroll the row, as Live 12 drops
        // the envelope bar's Position and Length together from a narrow window (a recording,
        // 2026-11-02). First to go is the read-out, then Position and Length, Start and End,
        // and Loop (decided 2026-12-16); the two choosers and Linked never leave. In the narrowest
        // windows those three don't fit either: the choosers narrow, so that Linked, which has no
        // other way in, stays whole inside the view.
        let mut bar = drop_whole::bar(detail::CONTROL_GAP)
            .yielding(device)
            .yielding(control);
        if let Some(target) = choice.one_lane() {
            let (link, unlinked) = region::bar(
                project,
                key,
                revision,
                target,
                &fields.controls,
                fields.drafts,
                fields.errors,
            );
            bar = bar.push(link);
            if let Some(unlinked) = unlinked {
                bar = bar
                    .leaving(Leaves::Loop as u8, unlinked.looping)
                    .leaving(Leaves::StartEnd as u8, unlinked.start_end)
                    .leaving(Leaves::PositionLength as u8, unlinked.position_length);
            }
        }
        // The chosen argument's message, read out in the room the rest leave: laid out after
        // them so they never move, and gone whole when that room runs short of its shortest
        // form (`Short::GiveWay`), so it leaves before any group does.
        if let Some(line) = line.filter(|line| !line.editable) {
            bar = bar.fill(
                0.0,
                crate::inspector::message_line::readout(
                    &fields.controls,
                    (key.track, key.slot),
                    line,
                    Short::GiveWay,
                ),
            );
        }
        bottom = bottom.push(inset(
            container(bar)
                .height(detail::CONTROL_HEIGHT)
                .align_y(iced::alignment::Vertical::Center),
        ));
    }
    // Measure one hit per event definition, at the real available width. Wrapping can add
    // rows, but changing selection cannot move the timeline. Point fields set the minimum.
    let label_height = iced::widget::text::LineHeight::default()
        .to_absolute(iced::Pixels(detail::TEXT_SIZE as f32))
        .0;
    let point_height = 2.0 * f32::from(detail::PANEL_INSET)
        + label_height
        + detail::LABEL_GAP
        + detail::CONTROL_HEIGHT;
    let mut candidates: Vec<Element<'static, Message>> =
        vec![container(Space::new()).height(point_height).into()];
    if let Some(clip) = project.clip(key.track, key.slot) {
        let mut seen = std::collections::HashSet::new();
        for (index, event) in clip.events.iter().enumerate() {
            if seen.insert(&event.definition) {
                candidates.push(crate::inspector::event_strip::hit_panel(
                    project, fields, index, event,
                ));
            }
        }
    }
    bottom
        .push(stack![
            crate::control::height_reserve::height_reserve(candidates),
            inspector
        ])
        .spacing(detail::CONTROL_GAP)
        .width(Length::Fill)
        .into()
}

/// The message line and the chooser bar take the panel's inset on both sides, so they start
/// at the x the hit and point rows below take inside `detail::panel` (decided 2026-12-17).
fn inset<'a>(bar: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(bar)
        .padding([0, detail::PANEL_INSET])
        .width(Length::Fill)
        .into()
}

/// The order the Envelopes bar's groups leave a narrow Detail View, first to leave first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
enum Leaves {
    PositionLength = 1,
    StartEnd,
    Loop,
}

#[cfg(test)]
mod tests;
