//! Pending edits commit before changing selection, and when widget focus leaves a field.
use crate::app::App;
use crate::drafts::{DraftKey, TrackField};
use crate::inspector;
use crate::messages::{EditMessage, Message};
use iced::advanced::widget::{
    Id, Operation,
    operation::{Focusable, Outcome},
};
use iced::{Rectangle, Task};

/// Refocus without submitting the draft, and put the cursor before the editable piece.
pub(crate) fn focus_at_start(key: DraftKey) -> Task<Message> {
    let id = key.input_id();
    iced::widget::operation::focus(id.clone())
        .chain(iced::widget::operation::move_cursor_to_front(id))
}

pub(crate) fn changed_field(message: &Message) -> Option<DraftKey> {
    match message {
        Message::Device(crate::device_chain::Action::Surface(
            crate::device_chain::surface_face::Action::Draft(key, _),
        )) => Some(*key),
        Message::Device(crate::device_chain::Action::Particles(
            crate::device_chain::particles_face::Action::Draft(key, _),
        )) => Some(*key),
        Message::Device(crate::device_chain::Action::Delivery(
            crate::device_chain::delivery_face::Action::Draft(key, _),
        )) => Some(*key),
        Message::Device(crate::device_chain::Action::Remap(
            crate::device_chain::remap_face::Action::Draft(key, _),
        )) => Some(*key),
        Message::Device(crate::device_chain::Action::Lfo(
            crate::device_chain::lfo_face::Action::Draft(key, _),
        )) => Some(*key),
        // The clipboard read after Cmd+V belongs to the field the field's own paste changed:
        // it must not commit that field as a click away would, before the rows are made.
        Message::Device(crate::device_chain::Action::Triggers(
            crate::device_chain::triggers_face::Action::Draft(key, _)
            | crate::device_chain::triggers_face::Action::Paste(key, _)
            | crate::device_chain::triggers_face::Action::Lines(key, ..)
            | crate::device_chain::triggers_face::Action::Ask(crate::browser::reference::Asked {
                key,
                ..
            }),
        )) => Some(*key),
        Message::TempoChanged(_) => Some(DraftKey::Tempo),
        Message::SignatureChanged(key, _) => Some(*key),
        Message::Edit(EditMessage::PathChanged(id, _)) => {
            Some(DraftKey::Track(*id, TrackField::Path))
        }
        Message::Inspector(
            inspector::Message::Draft(key, _)
            | inspector::Message::SceneDraft(key, _)
            | inspector::Message::Lines(key, ..)
            | inspector::Message::Ask(crate::browser::reference::Asked { key, .. }),
        ) => Some(*key),
        Message::Outputs(message) => crate::update::outputs::changed(message),
        Message::Map(crate::map_mode::Action::FieldChanged(id, cell, _)) => {
            Some(DraftKey::Mapping(*id, *cell))
        }
        Message::Device(crate::device_chain::Action::Monitor(
            crate::device_chain::monitor_face::Action::Filter(id, _),
        )) => Some(DraftKey::Monitor(*id)),
        _ => None,
    }
}

/// The name of the number box `key` is, if it is one whose refused text is given up for the
/// stored value (the Surface editor's Min, Max, Default and Threshold; the Particles settings).
pub(crate) fn number_box_name(app: &App, key: DraftKey) -> Option<String> {
    match key {
        DraftKey::Surface(..) => {
            crate::device_chain::surface_face::number_box_name(app, key).map(str::to_owned)
        }
        DraftKey::Particles(..) => crate::device_chain::particles_face::number_box_name(app, key),
        DraftKey::Delivery(_, field) => crate::device_chain::delivery_face::number_box_name(field),
        DraftKey::Remap(_, field) => crate::device_chain::remap_face::number_box_name(field),
        DraftKey::Lfo(_, field) => {
            Some(crate::device_chain::lfo_face::number_box_name(field).to_owned())
        }
        _ => None,
    }
}

pub(crate) fn value(app: &App, key: DraftKey) -> Option<String> {
    if key == DraftKey::Tempo {
        Some(app.tempo_input.clone())
    } else {
        app.drafts.values.get(&key).cloned()
    }
}

/// Query after the event has reached the widgets. Missing widgets count as blurred.
pub(crate) fn check(app: &App) -> Task<Message> {
    let Some(key) = app.pending_field else {
        return Task::none();
    };
    let Some(value) = value(app, key) else {
        return Task::none();
    };
    let generation = app.project_generation;
    // A block's lines are one field: the keyboard moving between them is no blur.
    check_any_focus(crate::block_lines::input_ids(key))
        .map(move |focused| Message::FieldFocusChecked(key, value.clone(), generation, focused))
}

pub(crate) fn check_widget_focus(id: iced::widget::Id) -> Task<bool> {
    check_any_focus(vec![id])
}

/// Whether any of `ids` holds the keyboard.
fn check_any_focus(ids: Vec<iced::widget::Id>) -> Task<bool> {
    iced::advanced::widget::operate(FocusCheck {
        ids,
        focused: false,
    })
}

struct FocusCheck {
    ids: Vec<Id>,
    focused: bool,
}
impl Operation<bool> for FocusCheck {
    fn focusable(&mut self, id: Option<&Id>, _: Rectangle, state: &mut dyn Focusable) {
        // The same field can show twice (a track's name in its header and in Detail), so
        // any focused copy counts.
        if id.is_some_and(|id| self.ids.contains(id)) {
            self.focused |= state.is_focused();
        }
    }
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<bool>)) {
        operate(self);
    }
    fn finish(&self) -> Outcome<bool> {
        Outcome::Some(self.focused)
    }
}

pub(crate) fn cancel(app: &mut App) {
    if let Some(key) = app.pending_field.take() {
        app.drafts.forget(key);
        if key == DraftKey::Tempo {
            app.tempo_input = crate::fields::format_tempo(app.project().tempo.bpm());
        }
        app.status.clear_transient();
    }
}

/// Whether the shared rejection check still follows an owner's commit.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Report {
    Check,
    /// The owner recorded the outcome itself.
    Settled,
}

/// Reuse Enter's handlers, with IDs captured before selection or event indices change.
/// Each domain's owner turns its draft into an edit; this only dispatches.
pub(crate) fn commit(app: &mut App) {
    let Some(key) = app.pending_field.take() else {
        return;
    };
    let Some(value) = value(app, key) else { return };
    let revision = app.project_revision();
    match key {
        DraftKey::Tempo => crate::transport::commit_tempo(app),
        DraftKey::SignatureNumerator | DraftKey::SignatureDenominator => {
            crate::transport::commit_signature(app, key);
            return;
        }
        DraftKey::Clip { track, slot, field } => {
            if crate::inspector::clip_panel_update::commit(app, track, slot, field, value)
                == Report::Settled
            {
                return;
            }
        }
        DraftKey::Scene { scene, field } => {
            crate::inspector::scene_update::commit(app, scene, field, value)
        }
        DraftKey::Surface(..) => crate::device_chain::surface_face::submit(app, key),
        DraftKey::Particles(..) => crate::device_chain::particles_face::submit(app, key),
        DraftKey::Delivery(..) => crate::device_chain::delivery_face::submit(app, key),
        DraftKey::Remap(..) => crate::device_chain::remap_face::submit(app, key),
        DraftKey::Lfo(..) => crate::device_chain::lfo_face::submit(app, key),
        DraftKey::Triggers(..) => {
            // A click away settles the typing; only Return keeps the keyboard in the field.
            let _ = crate::device_chain::triggers_face::submit(app, key);
            crate::device_chain::triggers_face::keeps_typing(app);
        }
        DraftKey::Track(track, field) => crate::track_detail::commit(app, track, field, value),
        DraftKey::Output(output, field) => crate::output_detail::commit(app, output, field, value),
        DraftKey::Mapping(mapping, cell) => crate::map_mode::commit(app, mapping, cell),
        DraftKey::Monitor(device) => crate::device_chain::monitor_face::commit(app, device),
    }
    if let Some(error) = error(app, key) {
        app.drafts.errors.insert(key, error.clone());
        app.status.show_error(error);
    } else if app.project_revision() == revision
        && let Some(error) = app.status.message().map(str::to_owned)
    {
        app.drafts.errors.insert(key, error);
    }
}

pub(crate) fn submitted_field(message: &Message) -> Option<DraftKey> {
    match message {
        Message::Device(crate::device_chain::Action::Surface(
            crate::device_chain::surface_face::Action::Submit(key),
        )) => Some(*key),
        Message::Device(crate::device_chain::Action::Particles(
            crate::device_chain::particles_face::Action::Submit(key),
        )) => Some(*key),
        Message::Device(crate::device_chain::Action::Delivery(
            crate::device_chain::delivery_face::Action::Submit(key),
        )) => Some(*key),
        Message::Device(crate::device_chain::Action::Remap(
            crate::device_chain::remap_face::Action::Submit(key),
        )) => Some(*key),
        Message::Device(crate::device_chain::Action::Lfo(
            crate::device_chain::lfo_face::Action::Submit(key),
        )) => Some(*key),
        Message::Device(crate::device_chain::Action::Triggers(
            crate::device_chain::triggers_face::Action::Submit(key),
        )) => Some(*key),
        Message::TempoSubmitted => Some(DraftKey::Tempo),
        Message::SignatureSubmitted(key) => Some(*key),
        Message::Edit(EditMessage::PathSubmitted(id, _)) => {
            Some(DraftKey::Track(*id, TrackField::Path))
        }
        Message::Outputs(message) => crate::update::outputs::submitted(message),
        Message::Map(crate::map_mode::Action::FieldSubmitted(id, cell)) => {
            Some(DraftKey::Mapping(*id, *cell))
        }
        Message::Device(crate::device_chain::Action::Monitor(
            crate::device_chain::monitor_face::Action::Submit(id),
        )) => Some(DraftKey::Monitor(*id)),
        Message::Inspector(message) => crate::inspector::follow_edit::submitted(message)
            .or_else(|| crate::inspector::scene_update::submitted(message))
            .or_else(|| crate::inspector::clip_panel_update::submitted(message)),
        _ => None,
    }
}

pub(crate) fn error(app: &App, key: DraftKey) -> Option<String> {
    app.drafts.errors.get(&key).cloned()
}
