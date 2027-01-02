//! What letting go of an item over a place does. One rule, Live's: the track under the pointer takes it, and the
//! empty space makes a track of the right kind, which for a receiver is an Output. `table` is the one place
//! that says so; the words beside the pointer, the mark in the grid and the drop itself all follow from its answer.
use super::{DropTarget, Item, presets, receivers, scripts};
use crate::app::App;
use qtable_engine::model::{
    ChainGap, DeviceId, DeviceRole, NewDevice, Project, Region, TrackId, device_refusal,
};

#[cfg(test)]
mod tests;

/// Where something that becomes a device goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Onto {
    /// The end of the track's chain, or a place in it.
    Track {
        track: TrackId,
        at: Option<ChainGap>,
    },
    /// A track of its own, added at the end.
    NewTrack,
}

/// What a drop does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Landing {
    /// A device, a preset or a receiver's node loads.
    Load(Onto),
    /// A script goes in the clip there, or makes one.
    Script { track: TrackId, slot: usize },
    /// The track sends to the app's Output too.
    Route(TrackId),
    /// The track sends to the app already, so there is nothing to do.
    Sends(TrackId),
    /// The receiver's Output is gone to: the one the set has, or a new one.
    Output(Option<TrackId>),
    /// The same, once the receiver has said where it takes OSC.
    AskOutput,
}

/// What a drop on the Outputs says of anything that needs a track.
const NO_TRACK: &str = "No track here: drop on a track";
/// What a drop of an app on Main says.
const NO_ROUTE: &str = "Drop on a track to route it there, or on the Outputs to add one";

/// What letting go of `item` over `target` does, or why it can't land, in the words the drag shows.
pub(super) fn landing(app: &App, item: &Item, target: DropTarget) -> Result<Landing, String> {
    let landing = table(app, item, target)?;
    let refused = match item {
        Item::Node(node) if matches!(landing, Landing::Load(_)) => {
            receivers::nothing_to_import(app, node)
        }
        Item::Preset(place) => presets::refusal(app, place),
        Item::Script(place) => scripts::refusal(app, place),
        _ => None,
    };
    refused.map_or(Ok(landing), Err)
}

/// What `target` means for `item`, whatever is wrong with the item itself.
pub(super) fn table(app: &App, item: &Item, target: DropTarget) -> Result<Landing, String> {
    let project = app.project();
    if let Item::Script(_) = item {
        return scripts::landing(project, target);
    }
    let place = target.track().and_then(|track| project.track(track));
    // Where a receiver makes its Output.
    let among_outputs = match place {
        // Whichever Output is under the pointer: a drop never changes where that one sends.
        Some(track) => track.capabilities().region == Region::Outputs,
        None => matches!(target, DropTarget::Empty | DropTarget::Outputs),
    };
    let Some(kind) = item.kind() else {
        let Item::App(id) = item else {
            return Err(NO_TRACK.to_owned());
        };
        let routes = place.filter(|track| track.capabilities().routes);
        if routes.is_none() && !among_outputs {
            return Err(NO_ROUTE.to_owned());
        }
        let destination = receivers::apps::destination(app, id)?;
        return Ok(match routes {
            // An app has no place in a chain, so there the drop is the track's.
            Some(track) if receivers::apps::sending(project, track.id, &destination).is_some() => {
                Landing::Sends(track.id)
            }
            Some(track) => Landing::Route(track.id),
            None => Landing::Output(project.output_sending_to(&destination)),
        });
    };
    // A server's own row stands for the whole receiver, so there it makes an Output as an app does.
    if let Item::Node(node) = item
        && among_outputs
        && receivers::is_server(app, item)
    {
        return Ok(match receivers::proposed(app, node.server) {
            Some(output) => Landing::Output(project.output_sending_to(&output?.destination)),
            None => Landing::AskOutput,
        });
    }
    let (track, at) = match target {
        DropTarget::Empty => return Ok(Landing::Load(Onto::NewTrack)),
        DropTarget::Outputs => return Err(NO_TRACK.to_owned()),
        DropTarget::Column(track) | DropTarget::Slot { track, .. } => (track, None),
        DropTarget::Chain { track, before } => (track, Some(ChainGap::before(before))),
    };
    let accepted = project
        .track(track)
        .is_some_and(|track| track.capabilities().accepts_device(&kind));
    if !accepted {
        return Err(device_refusal(&kind));
    }
    Ok(Landing::Load(Onto::Track { track, at }))
}

impl Landing {
    /// The place that lights, or shows the bar, while the drop would do this.
    pub(super) fn mark(self) -> Option<DropTarget> {
        Some(match self {
            Landing::Load(Onto::Track { track, at: None }) | Landing::Route(track) => {
                DropTarget::Column(track)
            }
            Landing::Load(Onto::Track {
                track,
                at: Some(gap),
            }) => DropTarget::Chain {
                track,
                before: gap.device(),
            },
            Landing::Load(Onto::NewTrack) => DropTarget::Empty,
            Landing::Script { track, slot } => DropTarget::Slot { track, slot },
            Landing::Output(Some(output)) => DropTarget::Column(output),
            Landing::Output(None) | Landing::AskOutput => DropTarget::Outputs,
            Landing::Sends(_) => return None,
        })
    }

    /// Whether letting go does nothing, so the words beside the pointer read dim.
    pub(super) fn is_idle(self) -> bool {
        matches!(self, Landing::Sends(_))
    }

    /// What the words beside the pointer promise. `name` is the item's.
    pub(super) fn words(self, project: &Project, name: &str) -> String {
        let of = |track: TrackId| project.track(track).map_or("", |track| track.name.as_str());
        match self {
            Landing::Load(Onto::Track { .. }) => name.to_owned(),
            Landing::Load(Onto::NewTrack) => format!("New track: {name}"),
            Landing::Script { track, slot } => scripts::words(project.clip(track, slot), name),
            Landing::Route(track) => format!("Send {} to {name}", of(track)),
            Landing::Sends(track) => format!("{} already sends to {name}", of(track)),
            Landing::Output(None) => format!("New Output: {name}"),
            Landing::Output(Some(_)) => format!("Go to Output: {name}"),
            // Whether the set has it already shows only once the receiver has answered.
            Landing::AskOutput => format!("Add as Output: {name}"),
        }
    }
}

/// What a track added for a device of `kind` called `name` is called: a source names it, as an instrument
/// does in Live, and a processor or a modulator leaves it the name any new track gets.
pub(super) fn new_track_name(app: &App, kind: NewDevice, name: &str) -> String {
    match kind.role() {
        DeviceRole::Source => name.to_owned(),
        DeviceRole::Processor | DeviceRole::Modulator => crate::edit_actions::next_track_name(app),
    }
}

/// The devices on the track `onto` names; none for one still to be made.
pub(super) fn devices_on(project: &Project, onto: Onto) -> Vec<DeviceId> {
    let Onto::Track { track, .. } = onto else {
        return Vec::new();
    };
    project
        .track(track)
        .map(|track| track.devices.iter().map(|device| device.id).collect())
        .unwrap_or_default()
}

/// The track a load just went on, and the device it placed: the one not among `before`
/// (`devices_on`, asked first).
pub(super) fn placed(
    project: &Project,
    onto: Onto,
    before: &[DeviceId],
) -> Option<(TrackId, DeviceId)> {
    let track = match onto {
        Onto::Track { track, .. } => project.track(track),
        Onto::NewTrack => project.tracks.last(),
    }?;
    let new = |device: &DeviceId| !before.contains(device);
    let device = track.devices.iter().map(|device| device.id).find(new)?;
    Some((track.id, device))
}

/// Select what a load placed (`placed`), show it in the Detail View, and bring a track made for it into view.
pub(super) fn show(app: &mut App, onto: Onto, (track, device): (TrackId, DeviceId)) {
    super::select_device(app, track, device);
    if onto == Onto::NewTrack {
        super::request_column(app, track);
    }
}
