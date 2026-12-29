//! Hit argument edits from the strip under the timeline; types belong to the Surface definition.
use super::{Message, event_editor, field_key};
use crate::app::App;
use crate::drafts::ClipField;
use crate::inspector_update::execute_inspector_edit;
use qtable_engine::edit::ProjectEdit;
use qtable_engine::model::{Chance, Event, OscArgument, Project, TrackId};

pub(crate) fn event(project: &Project, track: TrackId, slot: usize, index: usize) -> Option<Event> {
    super::clip_panel_update::clip(project, track, slot)?
        .events
        .get(index)
        .cloned()
}

/// Handles lane and hit messages; returns any other message for the caller.
pub(crate) fn handle(app: &mut App, message: Message) -> Option<Message> {
    match message {
        Message::GoToDevice(track, reference) => {
            crate::device_chain::go_to_event(app, track, reference)
        }
        Message::GoToParameter(track, argument) => {
            crate::device_chain::go_to_argument(app, track, &argument)
        }
        Message::ChooseDevice(track, slot, device) => {
            super::lane_view::choose_device(app, track, slot, device)
        }
        Message::ChooseControl(track, slot, target) => {
            super::lane_view::choose_control(app, track, slot, target)
        }
        Message::ChooseTab(track, slot, tab) => super::lane_view::choose_tab(app, track, slot, tab),
        Message::OnlyAdjusted(track, slot) => {
            super::lane_view::toggle_only_adjusted(app, track, slot)
        }
        Message::OtherEnvelopes => super::lane_view::toggle_other_envelopes(app),
        Message::PointText(track, slot, field, text) => {
            event_editor::commit_text(app, track, slot, field, &text)
        }
        Message::PointValue(track, slot, value) => {
            event_editor::choose_value(app, track, slot, value)
        }
        Message::PointWay(track, slot, way) => event_editor::choose_way(app, track, slot, way),
        Message::RemoveEvent(track, slot, event) => event_editor::remove(app, track, slot, event),
        Message::Argument(track, slot, index, argument, kind, raw) => {
            let key = field_key(
                track,
                slot,
                ClipField::EventArgument {
                    event: index,
                    argument,
                },
            );
            match super::parse_argument(&kind, &raw) {
                Ok(parsed) => {
                    let parsed =
                        within_range(app.project(), track, slot, (index, argument), parsed);
                    if let Some(mut value) = event(app.project(), track, slot, index)
                        && let Some(slot_value) = value.arguments.get_mut(argument)
                    {
                        *slot_value = parsed;
                        set_argument(app, track, slot, index, argument, value);
                    }
                }
                Err(error) => {
                    app.drafts.errors.insert(key, error);
                }
            }
        }
        Message::HitChance(track, slot, index, text) => chance(app, track, slot, index, &text),
        Message::HitPath(track, slot, hits, variable, text) => {
            super::hit_path::submit(app, (track, slot), hits, variable, &text);
        }
        Message::TypedLane(track, slot, text) => {
            super::message_field::submit(app, (track, slot), &text);
        }
        other => return Some(other),
    }
    None
}

/// A typed number past its argument's Min or Max, where it has them, gives that end.
fn within_range(
    project: &Project,
    track: TrackId,
    slot: usize,
    (index, argument): (usize, usize),
    typed: OscArgument,
) -> OscArgument {
    let range = event(project, track, slot, index).and_then(|event| {
        let field = super::event_strip::hit_fields(project, track, &event).get(argument)?;
        super::event_strip::number_range(field)
    });
    match (typed, range) {
        (OscArgument::Int(n), Some([min, max])) => {
            OscArgument::Int(f64::from(n).max(min.ceil()).min(max.floor()) as i32)
        }
        (OscArgument::Float(n), Some([min, max])) => {
            OscArgument::Float(n.max(min as f32).min(max as f32))
        }
        (typed, _) => typed,
    }
}

fn set_argument(
    app: &mut App,
    track: TrackId,
    slot: usize,
    index: usize,
    argument: usize,
    value: Event,
) {
    execute_inspector_edit(
        app,
        field_key(
            track,
            slot,
            ClipField::EventArgument {
                event: index,
                argument,
            },
        ),
        ProjectEdit::UpdateEvent {
            track,
            slot,
            event: index,
            value,
        },
    );
}

/// A hit's Chance typed in the strip: a whole percentage, with or without its `%`, as the
/// follow action's percentages read. Anything else stays in the field, outlined.
fn chance(app: &mut App, track: TrackId, slot: usize, index: usize, text: &str) {
    let key = field_key(track, slot, ClipField::HitChance { event: index });
    let chance = match crate::fields::parse_percent(text) {
        Ok(percent) => Chance::new(percent).expect("a percentage from 0 to 100"),
        Err(error) => {
            app.drafts.errors.insert(key, error);
            return;
        }
    };
    let Some(mut value) = event(app.project(), track, slot, index) else {
        return;
    };
    value.chance = chance;
    execute_inspector_edit(
        app,
        key,
        ProjectEdit::UpdateEvent {
            track,
            slot,
            event: index,
            value,
        },
    );
}
