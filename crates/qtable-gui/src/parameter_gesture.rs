//! One home for a parameter gesture on any automatable argument, keyed by the model's
//! `FieldRef`: the Surface face's Slider and Dial both use it.
//!
//! The gesture decides only *when* its panel submits `SetParameter`: each drag step in
//! Continuous and Every Frame, and only on release in On Release, where the drag is held here
//! as a preview. A double click (`Control::default_to`) publishes the default as a release.
//! The gesture never decides automation override; the engine does, on the edit it receives
//! (the parameter curves design, section 3).
use crate::app::App;
use qtable_engine::model::{DeviceRef, FieldRef, JointControl, SendMode};
use qtable_engine::scheduler::AutomationValue;
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// How long a submitted field shows its stored value while the engine's published automation
/// catches up: the worker publishes at most every 33 ms, and the fast poll lasts 500 ms.
const SUBMITTED_FOR: Duration = Duration::from_millis(250);

/// The On Release drags in progress: the value each shows, not yet sent, and the fields the
/// GUI submitted a moment ago. GUI session state.
#[derive(Debug, Default)]
pub(crate) struct State {
    held: HashMap<FieldRef, f64>,
    submitted: HashMap<FieldRef, Instant>,
}

impl State {
    pub(crate) fn held(&self, field: &FieldRef) -> Option<f64> {
        self.held.get(field).copied()
    }

    /// Shows `value` for the field without sending it.
    pub(crate) fn hold(&mut self, field: &FieldRef, value: f64) {
        self.held.insert(field.clone(), value);
    }

    /// Ends every hold without sending: the set they previewed has changed under them.
    pub(crate) fn clear_held(&mut self) {
        self.held.clear();
    }

    /// Ends the field's hold, if any, without sending.
    pub(crate) fn end(&mut self, field: &FieldRef) {
        self.held.remove(field);
    }

    /// Notes that the GUI just sent `field` to the engine, whose published value lags the edit.
    pub(crate) fn submitted(&mut self, field: &FieldRef, at: Instant) {
        self.submitted
            .retain(|_, sent| at.duration_since(*sent) < SUBMITTED_FOR);
        self.submitted.insert(field.clone(), at);
    }

    /// Whether the GUI submitted `field` within the last moments before `now`.
    pub(crate) fn just_submitted(&self, field: &FieldRef, now: Instant) -> bool {
        self.submitted
            .get(field)
            .is_some_and(|sent| now.saturating_duration_since(*sent) < SUBMITTED_FOR)
    }

    /// Ends every Surface device's hold: the face that showed them was reset.
    pub(crate) fn end_chain(&mut self) {
        self.held
            .retain(|field, _| !matches!(field.parameter.device, DeviceRef::Chain(_)));
    }

    #[cfg(test)]
    pub(crate) fn is_empty(&self) -> bool {
        self.held.is_empty()
    }

    /// The fields held on Surface devices.
    pub(crate) fn chain_fields(&self) -> impl Iterator<Item = &FieldRef> {
        self.held
            .keys()
            .filter(|field| matches!(field.parameter.device, DeviceRef::Chain(_)))
    }
}

/// Whether the argument follows a clip envelope.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AutomationState {
    Following,
    /// A hand's move took it from the envelope: the stored value is the one in force.
    Overridden,
    /// A clip or a Triggers row wrote it over the envelope: drawn as overridden, but nothing
    /// stored the value, so the published one is in force.
    Written,
    None,
}

impl AutomationState {
    /// Whether something took the argument from its envelope, by hand or by a write.
    pub(crate) fn overridden(self) -> bool {
        matches!(self, Self::Overridden | Self::Written)
    }
}

/// What the engine reports for a driven argument: its effective value (the curve while
/// following, or the curve's last after its clip stopped) and how that value relates to the
/// control. The one reading of `AutomationValue`: a held value drives nothing, so it maps to
/// `AutomationState::None` here and nowhere else.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Effective {
    pub value: f64,
    pub state: AutomationState,
}

impl Effective {
    pub(crate) fn of(reported: &AutomationValue) -> Self {
        use qtable_engine::scheduler::AutomationState as Engine;
        Self {
            value: reported.value,
            state: match reported.state {
                Engine::Following => AutomationState::Following,
                Engine::Overridden => AutomationState::Overridden,
                Engine::Written => AutomationState::Written,
                Engine::Held => AutomationState::None,
            },
        }
    }

    /// The engine's state for this reading: a value no envelope drives is one it holds.
    fn engine_state(&self) -> qtable_engine::scheduler::AutomationState {
        use qtable_engine::scheduler::AutomationState as Engine;
        match self.state {
            AutomationState::Following => Engine::Following,
            AutomationState::Overridden => Engine::Overridden,
            AutomationState::Written => Engine::Written,
            AutomationState::None => Engine::Held,
        }
    }

    /// A manual change or a write has overridden the envelope.
    pub(crate) fn overridden(&self) -> bool {
        self.state.overridden()
    }
}

/// The engine's runtime effective value of `field` among the published automation, which
/// runs independently of project edits.
pub(crate) fn effective_in(automation: &[AutomationValue], field: &FieldRef) -> Option<Effective> {
    automation
        .iter()
        .find(|value| value.field == *field)
        .map(Effective::of)
}

fn effective(app: &App, field: &FieldRef) -> Option<Effective> {
    effective_in(&app.snapshot.automation, field)
}

/// Whether any argument is overridden, in the published automation.
pub(crate) fn any_overridden(automation: &[AutomationValue]) -> bool {
    automation
        .iter()
        .any(|value| Effective::of(value).overridden())
}

/// One drag step. In On Release it holds the value and returns `None`; otherwise it ends any
/// hold and returns the value for the panel to submit, unless it would change nothing.
pub(crate) fn drag(app: &mut App, field: &FieldRef, value: f64) -> Option<f64> {
    if on_release(app, field) {
        app.parameter_gesture.hold(field, value);
        None
    } else {
        app.parameter_gesture.end(field);
        changes(app, field, value).then_some(value)
    }
}

/// The gesture ended at `value`: a mouse release, a window blur, or the double-click reset
/// (`Control::default_to` publishes the default as a release). Ends the hold and returns the
/// value to submit, once, if it changes the model or what the engine drives.
pub(crate) fn release(app: &mut App, field: &FieldRef, value: f64) -> Option<f64> {
    app.parameter_gesture.end(field);
    changes(app, field, value).then_some(value)
}

/// `drag`, or `release` at its end, for a control that plays several arguments of one parameter: says
/// whether to submit `set`. All of it goes, also an argument that didn't change, if any of it would
/// change something: a hand on the control has them all.
pub(crate) fn together(app: &mut App, set: &[(FieldRef, f64)], released: bool) -> bool {
    let holds = !released && set.first().is_some_and(|(field, _)| on_release(app, field));
    for (field, value) in set {
        if holds {
            app.parameter_gesture.hold(field, *value);
        } else {
            app.parameter_gesture.end(field);
        }
    }
    !holds && (set.iter()).any(|(field, value)| changes(app, field, *value))
}

/// The arguments that the control which plays `field` plays: every one that a joint control takes with
/// it, else itself.
pub(crate) fn played_with(app: &App, field: &FieldRef) -> Vec<FieldRef> {
    let DeviceRef::Chain(device) = field.parameter.device;
    let project = app.project();
    let taken = || {
        let (_, device) = project.device(device)?;
        let surface = device.surface_view(&project.definitions)?;
        let fields = &surface.parameter(&field.parameter.key)?.fields;
        let position = fields.iter().position(|f| f.key == field.field)?;
        let (first, joint) = JointControl::taking(fields, position)?;
        let taken = fields.get(joint.positions(first))?.iter();
        Some(taken.map(|taken| FieldRef {
            field: taken.key.clone(),
            ..field.clone()
        }))
    };
    taken().map_or_else(|| vec![field.clone()], Iterator::collect)
}

/// Whether submitting `value` replaces something: the stored value, or an effective value the
/// engine drives (a curve, or the curve's last value held after a stop) that differs from it,
/// even when the stored base already equals `value`.
fn changes(app: &App, field: &FieldRef, value: f64) -> bool {
    app.project()
        .field(field)
        .is_some_and(|stored| stored.value != value)
        || effective(app, field).is_some_and(|current| current.value != value)
}

/// Notes that the GUI submitted `field`, so its control shows the stored value until the
/// engine's published automation reflects the edit.
pub(crate) fn submitted(app: &mut App, field: &FieldRef) {
    app.parameter_gesture.submitted(field, Instant::now());
}

/// What the control shows: the drag preview (while the argument sends On Release), else the
/// stored value while the GUI just submitted it (the engine's published value lags a manual
/// edit), else the engine's value in force (`qtable_engine::scheduler::in_force`: the stored
/// value while a hand overrides, else the effective value, else the stored value). `None` when the
/// field no longer exists.
pub(crate) fn shown_value(app: &App, field: &FieldRef) -> Option<f64> {
    shown_from(app, field, Instant::now(), effective)
}

/// `shown_value` of a field known to be there, whose stored value the caller has at hand. Nothing is looked up in
/// the set.
pub(crate) fn shown_over(app: &App, field: &FieldRef, stored: f64) -> f64 {
    let shown = shown_with(app, field, Instant::now(), effective, || Some(stored));
    shown.unwrap_or(stored)
}

fn shown_from(
    app: &App,
    field: &FieldRef,
    now: Instant,
    source: impl FnOnce(&App, &FieldRef) -> Option<Effective>,
) -> Option<f64> {
    let stored = || Some(app.project().field(field)?.value);
    shown_with(app, field, now, source, stored)
}

fn shown_with(
    app: &App,
    field: &FieldRef,
    now: Instant,
    source: impl FnOnce(&App, &FieldRef) -> Option<Effective>,
    stored: impl FnOnce() -> Option<f64>,
) -> Option<f64> {
    // A hold is an On Release preview: a mode changed under it (undo, another client) hides it.
    if let Some(held) = app
        .parameter_gesture
        .held(field)
        .filter(|_| on_release(app, field))
    {
        return Some(held);
    }
    let stored = stored()?;
    // A fresh edit shows its stored value: the engine's published one lags it.
    if app.parameter_gesture.just_submitted(field, now) {
        return Some(stored);
    }
    // Else the engine's one rule for the value in force, which Capture to Clip records too.
    let published = source(app, field).map(|driven| (driven.value, driven.engine_state()));
    Some(qtable_engine::scheduler::in_force(stored, published))
}

/// For the control's automation LED and its Re-Enable Automation entry.
pub(crate) fn automation_state(app: &App, field: &FieldRef) -> AutomationState {
    effective(app, field).map_or(AutomationState::None, |driven| driven.state)
}

/// Where the clip that drives `field` has gone on to while something overrides it.
pub(crate) fn clip_value(app: &App, field: &FieldRef) -> Option<f64> {
    let mut reported = app.snapshot.automation.iter();
    reported.find(|value| value.field == *field)?.clip
}

fn on_release(app: &App, field: &FieldRef) -> bool {
    app.project()
        .parameter(&field.parameter)
        .is_some_and(|p| p.output.send_mode == SendMode::OnRelease)
}

#[cfg(test)]
mod tests;

/// Shared hook for any automatable control, including future lane headers: the automation LED
/// from `automation_state`, and the context menu.
pub(crate) fn menu<'a>(
    app: &App,
    widget: iced::Element<'a, crate::Message>,
    subject: &crate::info::Subject,
) -> iced::Element<'a, crate::Message> {
    menu_at(app, Default::default(), widget, subject)
}

/// `menu` with the marks at `place`.
pub(crate) fn menu_at<'a>(
    app: &App,
    place: crate::control::corner::Place,
    widget: iced::Element<'a, crate::Message>,
    subject: &crate::info::Subject,
) -> iced::Element<'a, crate::Message> {
    let field = subject_field(app, subject);
    menu_over(app, place, widget, field.as_slice(), subject)
}

/// `menu_at` for a control over the arguments `fields`: its one LED says the control was taken from its clip if
/// any of them was, else that a clip drives it if one drives any. Its sine says that a modulator moves one.
pub(crate) fn menu_over<'a>(
    app: &App,
    place: crate::control::corner::Place,
    widget: iced::Element<'a, crate::Message>,
    fields: &[FieldRef],
    subject: &crate::info::Subject,
) -> iced::Element<'a, crate::Message> {
    use crate::control::automation_mark::Mark;
    use crate::control::corner::{Marks, marked};
    let led = |field| mark(automation_state(app, field));
    let taken = fields.iter().filter_map(led);
    let led = taken.max_by_key(|mark| *mark == Mark::Overridden);
    let sine = crate::modulation_marks::sine(app, fields);
    let clicked = sine.filter(|_| !place.typing);
    let moved = clicked.and_then(|_| crate::modulation_marks::first_moved(app, fields));
    let on_sine = moved.map(crate::sidebar::modulation::show);
    let widget = marked(
        place,
        widget,
        Marks { led, sine },
        on_sine,
        fields.first(),
        &app.theme,
    );
    iced::widget::mouse_area(widget)
        .on_right_press(crate::Message::AutomationMenu(subject.clone()))
        .into()
}

/// The LED a control shows for its argument's state.
pub(crate) fn mark(state: AutomationState) -> Option<crate::control::automation_mark::Mark> {
    use crate::control::automation_mark::Mark;
    match state {
        AutomationState::Following => Some(Mark::Following),
        AutomationState::Overridden | AutomationState::Written => Some(Mark::Overridden),
        AutomationState::None => None,
    }
}

/// The track an automatable control belongs to; None for a Browser row, which has none.
pub(crate) fn subject_track(
    subject: &crate::info::Subject,
) -> Option<qtable_engine::model::TrackId> {
    use crate::info::Subject;
    match subject {
        Subject::Path(track)
        | Subject::TargetPath(track, _)
        | Subject::DevicePath(track, _)
        | Subject::Trigger(track, _)
        | Subject::Hit { track, .. } => Some(*track),
        Subject::Line(source) => Some(source.track),
        Subject::Offer(told) => Some(told.track),
        Subject::BlockLine(inner, _) => subject_track(inner),
        Subject::SurfaceField(entry, _) | Subject::SurfaceEntry(entry) => Some(entry.track()),
        Subject::Receiver(_)
        | Subject::ReceiverNode(_)
        | Subject::ReceiverForm(..)
        | Subject::ReceiverImport(..)
        | Subject::ReceiverOutput(_)
        | Subject::ReceiverApp(_)
        | Subject::Sent(_)
        | Subject::PresetFolder(_)
        | Subject::Preset(_)
        | Subject::ScriptFolder(_)
        | Subject::Script(_)
        | Subject::Monitor(_)
        | Subject::Word(..)
        | Subject::InMessage(..)
        | Subject::Entry(_) => None,
    }
}

/// The argument an automatable control drives, when it still exists.
pub(crate) fn subject_field(app: &App, subject: &crate::info::Subject) -> Option<FieldRef> {
    subject
        .parameter_field()
        .filter(|field| app.project().contains_field(field))
}
