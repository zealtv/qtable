//! A send's source as the GUI names it: "Dial cutoff" for a parameter's control, "Pad hit" for
//! an event whose pad was pressed by hand, "clip 3" for a clip, and the Output's name for the Output's own
//! send. Where the strip sums several tracks (an Output, Main or a Group), the track comes
//! first: "6 Pad · Dial cutoff". A parameter that a modulator moves names that: "LFO → Lights · Dimmer", the
//! modulator as every list calls it (`modulation_names::in_set`).
//!
//! The engine hands over ids (`qtable_engine::source::Source`); names are found here, from the
//! project, when a table is built, never on the send path. A source whose track, control or
//! clip has gone since the send reads "gone", never an id.
use qtable_engine::model::Track;
use qtable_engine::model::{
    Control, Device, DeviceHost, DeviceId, DeviceRef, JointControl, Project, TrackId, TrackKind,
};
use qtable_engine::source::{KeyId, Source};
use std::cell::OnceCell;
use std::collections::HashMap;

/// What a source reads as when what it names is no longer in the project.
pub(crate) const GONE: &str = "gone";

/// The words for a control of one argument, as the Surface's Control dropdown offers them.
fn control_word(control: Control) -> &'static str {
    match control {
        Control::Slider => "Slider",
        Control::Dial => "Dial",
        Control::NumberBox => "Number box",
        Control::Toggle => "Toggle",
        Control::Enum => "Enum",
        Control::Text => "Text",
        // Only an event's own: a parameter's goes by its Swatch or Picker.
        Control::Colour => "Text",
    }
}

/// Names sources against one project, for one strip.
pub(crate) struct Namer<'a> {
    project: &'a Project,
    /// Name the track too: the strip sums sends from several tracks.
    track_first: bool,
    /// What moves each parameter, gathered at the first name that asks.
    movers: OnceCell<Movers>,
    /// What each modulator is called, gathered at the first name that has one.
    modulators: OnceCell<HashMap<DeviceId, String>>,
}

/// The modulators that move each parameter, by its device and key.
type Movers = HashMap<(DeviceId, KeyId), Vec<DeviceId>>;

impl<'a> Namer<'a> {
    /// A namer for the strip `strip`: an Output, Main or Group sums several tracks' sends, so
    /// its names lead with the track; a track's own do not.
    pub(crate) fn for_strip(project: &'a Project, strip: TrackId) -> Self {
        let track_first = project
            .track(strip)
            .is_some_and(|track| track.kind != TrackKind::Track);
        Self {
            project,
            track_first,
            movers: OnceCell::new(),
            modulators: OnceCell::new(),
        }
    }

    /// The track as a column shows it: Live's number, then the name ("6 Pad").
    fn track_label(&self, track: &Track) -> String {
        match self
            .project
            .track_facts(track.id)
            .and_then(|facts| facts.number)
        {
            Some(number) => format!("{number} {}", track.name),
            None => track.name.clone(),
        }
    }

    pub(crate) fn name(&self, source: Source) -> String {
        if let Source::Output(output) = source {
            return self
                .project
                .track(output)
                .map_or_else(|| GONE.to_owned(), |track| track.name.clone());
        }
        let Some(track) = source.track().and_then(|id| self.project.track(id)) else {
            return GONE.to_owned();
        };
        // First, since it has the whole of the name: a parameter is looked up once, moved or not.
        if let Some(moved) = self.moved(track, source) {
            return moved;
        }
        let Some(what) = self.what(track, source) else {
            return GONE.to_owned();
        };
        if self.track_first {
            format!("{} \u{b7} {what}", self.track_label(track))
        } else {
            what
        }
    }

    /// A parameter that a modulator moves reads by what moves it and where it is, as a list of modulations has it:
    /// `LFO \u{2192} Lights \u{b7} Dimmer`. The message is still the control's, and its source says no more than that; which
    /// modulators are joined to it is the set's to say. None where none is, or each is switched off.
    fn moved(&self, track: &Track, source: Source) -> Option<String> {
        let Source::Parameter {
            device: DeviceRef::Chain(id),
            key,
            ..
        } = source
        else {
            return None;
        };
        let movers = self.movers.get_or_init(|| self.movers()).get(&(id, key))?;
        let names = || crate::modulation_names::in_set(self.project);
        let first = self.modulators.get_or_init(names).get(movers.first()?)?;
        let control = self.parameter_name(track, DeviceRef::Chain(id), key)?;
        let device = &track.device(id)?.name;
        let mut place = format!("{device} \u{b7} {control}");
        if self.track_first {
            place = format!("{} \u{b7} {place}", self.track_label(track));
        }
        let more = match movers.len() {
            1 => String::new(),
            count => format!(" + {} more", count - 1),
        };
        Some(format!("{first}{more} \u{2192} {place}"))
    }

    fn movers(&self) -> Movers {
        let mut movers = Movers::new();
        for (_, modulator) in self.project.modulators().filter(|(_, held)| held.active) {
            for row in modulator.kind.modulation().iter().filter(|row| row.on) {
                if !self.project.is_modulation_target(&row.target) {
                    continue;
                }
                let DeviceRef::Chain(device) = row.target.parameter.device;
                let key = KeyId::of(&row.target.parameter.key.0);
                let held = movers.entry((device, key)).or_default();
                // One that moves both halves of a pad is one.
                if !held.contains(&modulator.id) {
                    held.push(modulator.id);
                }
            }
        }
        movers
    }

    /// Whether the source's control, event or clip is still in the project: what a click can
    /// reveal. An Output's own send names no control, so there is nothing to reveal.
    pub(crate) fn exists(&self, source: Source) -> bool {
        !matches!(source, Source::Output(_))
            && source
                .track()
                .and_then(|id| self.project.track(id))
                .and_then(|track| self.what(track, source))
                .is_some()
    }

    /// The parameter's own name; None if it has gone. It goes through all that the device has, so a name asks once.
    fn parameter_name(&self, track: &Track, device: DeviceRef, key: KeyId) -> Option<String> {
        #[cfg(test)]
        tests::LOOKED_UP.set(tests::LOOKED_UP.get() + 1);
        let host = track.host(&self.project.definitions, device)?;
        let parameters = host.parameters().into_iter();
        let mut named = parameters.filter(|parameter| KeyId::of(&parameter.key.0) == key);
        Some(named.next()?.name.into_owned())
    }

    /// The control or clip itself, without its track; None if it has gone.
    fn what(&self, track: &Track, source: Source) -> Option<String> {
        match source {
            Source::Parameter { device, key, .. } => {
                let name = self.parameter_name(track, device, key)?;
                let word = Self::device_of(track, source)
                    .and_then(|device| device.surface_view(&self.project.definitions))
                    .and_then(|target| {
                        target
                            .parameters()
                            .iter()
                            .find(|parameter| KeyId::of(&parameter.key.0) == key)
                    })
                    .and_then(|parameter| {
                        // An argument that takes a variable has no control on the face.
                        let own: Vec<_> = parameter
                            .fields
                            .iter()
                            .filter(|f| f.has_control())
                            .collect();
                        // One control over all of them names them, whatever each would have itself.
                        // Several with a control each have no one word.
                        let whole = JointControl::all(&parameter.fields)
                            .find(|(first, joint)| joint.positions(*first).len() == own.len());
                        match (whole, &own[..]) {
                            (Some((_, joint)), _) => Some(joint.kind.name()),
                            (None, [field]) => Some(control_word(field.control)),
                            _ => None,
                        }
                    });
                Some(match word {
                    Some(word) => format!("{word} {name}"),
                    None => name,
                })
            }
            Source::Control { key, .. } => {
                let device = Self::device_of(track, source)?;
                let event = DeviceHost::new(device, &self.project.definitions)
                    .events()
                    .into_iter()
                    .find(|event| KeyId::of(&event.key.0) == key)?;
                Some(format!("Pad {}", event.display_name()))
            }
            Source::Clip { clip, .. } | Source::Script { clip, .. } => {
                let (slot, found) = track.slots.iter().enumerate().find_map(|(slot, s)| {
                    s.clip.as_ref().filter(|c| c.id == clip).map(|c| (slot, c))
                })?;
                // A clip with no name reads as its first message (`Clip::label`).
                let label = found.label();
                Some(if label.is_empty() {
                    format!("clip {}", slot + 1)
                } else {
                    format!("clip {label}")
                })
            }
            // A generator's stream reads as its device and its declared output: "Particles ·
            // Update". The declaration comes from the stored device, so the name needs no
            // generator to be running.
            Source::Generator { device, key, .. } => {
                let device = track.devices.iter().find(|d| d.id == device)?;
                let output = device
                    .kind
                    .stream()?
                    .outputs
                    .into_iter()
                    .find(|output| KeyId::of(&output.key) == key)?;
                Some(format!("{} \u{b7} {}", device.name, output.name))
            }
            Source::Output(_) => None,
        }
    }

    fn device_of(track: &Track, source: Source) -> Option<&Device> {
        match source {
            Source::Parameter {
                device: qtable_engine::model::DeviceRef::Chain(id),
                ..
            }
            | Source::Control {
                device: qtable_engine::model::DeviceRef::Chain(id),
                ..
            } => track.devices.iter().find(|device| device.id == id),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests;
