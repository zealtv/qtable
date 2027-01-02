//! The scripts there are to play, each as its clip's text was read. They are read with the send controls
//! (`parameter_controls::Controls`), off the scheduler's thread, and again only where a text changed.
use super::controls::Found;
use crate::model::{ClipId, Definitions, FieldRef, Project, Track};
use crate::script::{Mistake, Program};
use crate::source::KeyId;
use std::collections::HashMap;
use std::sync::Arc;

/// A clip's text that can be read, as read, and as its track has the controls it names.
pub(in crate::scheduler) struct Playable {
    pub text: String,
    /// The text in a word, as a hit of it is told to a client.
    pub id: KeyId,
    pub program: Arc<dyn Program>,
    /// Whether a row of it sets a control.
    pub writes: bool,
    pub(super) found: Vec<Found>,
}

impl Playable {
    pub(super) fn new(
        text: &str,
        program: Arc<dyn Program>,
        definitions: &Definitions,
        track: &Track,
    ) -> Self {
        Self {
            text: text.to_owned(),
            id: KeyId::of(text),
            writes: program.reads().iter().any(|named| named.set),
            found: Found::all(&*program, definitions, track),
            program,
        }
    }
}

/// What came of reading a clip's text.
#[derive(Clone)]
pub(in crate::scheduler) enum Read {
    Plays(Arc<Playable>),
    /// It has a mistake, in the words every client says it in (`clip_script::unplayable`).
    Mistaken(Arc<Unread>),
}

pub(in crate::scheduler) struct Unread {
    text: String,
    pub mistake: Mistake,
}

impl Read {
    /// None for a text that holds nothing, which is no script.
    fn of(text: &str, definitions: &Definitions, track: &Track) -> Option<Self> {
        if text.trim().is_empty() {
            return None;
        }
        if let Some(mistake) = crate::clip_script::unplayable(text) {
            let text = text.to_owned();
            return Some(Self::Mistaken(Arc::new(Unread { text, mistake })));
        }
        let program = crate::script::read(text).ok()?;
        let playable = Playable::new(text, program, definitions, track);
        Some(Self::Plays(Arc::new(playable)))
    }

    /// This reading on `track` as it is now: itself, where that has the controls it names as it had them.
    fn on(&self, definitions: &Definitions, track: &Track) -> Self {
        if let Self::Plays(held) = self
            && held.names_any()
        {
            let program = Arc::clone(&held.program);
            let now = Playable::new(&held.text, program, definitions, track);
            if now.found != held.found {
                return Self::Plays(Arc::new(now));
            }
        }
        self.clone()
    }

    /// Whether `other` is this very reading.
    fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Plays(a), Self::Plays(b)) => Arc::ptr_eq(a, b),
            (Self::Mistaken(a), Self::Mistaken(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }

    fn text(&self) -> &str {
        match self {
            Self::Plays(playable) => &playable.text,
            Self::Mistaken(unread) => &unread.text,
        }
    }
}

/// Every clip's that has one. A set with none holds nothing here, so that a copy of its planner copies
/// nothing for it.
#[derive(Clone, Default)]
pub(in crate::scheduler) struct Programs(Option<Arc<HashMap<ClipId, Read>>>);

impl Programs {
    pub fn get(&self, clip: ClipId) -> Option<&Read> {
        self.0.as_ref()?.get(&clip)
    }

    pub fn clips(&self) -> impl Iterator<Item = ClipId> + '_ {
        self.0.iter().flat_map(|all| all.keys().copied())
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_none()
    }

    /// Whether `clip` has the very reading in `other` that it has here.
    pub fn same_for(&self, other: &Self, clip: ClipId) -> bool {
        match (self.get(clip), other.get(clip)) {
            (None, None) => true,
            (Some(a), Some(b)) => a.same(b),
            _ => false,
        }
    }

    /// Whether `other` is this very reading.
    pub fn same(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (None, None) => true,
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }

    /// Add to `targets` the controls that the scripts set and it hasn't got.
    pub fn add_targets(&self, targets: &mut Vec<FieldRef>) {
        let reads = self.0.iter().flat_map(|all| all.values());
        let plays = reads.filter_map(|read| match read {
            Read::Plays(playable) => Some(playable),
            Read::Mistaken(_) => None,
        });
        let mut found: Vec<_> = plays.flat_map(|playable| playable.targets()).collect();
        // The map has no order, and the list is compared with the last.
        found.sort_by_cached_key(|field| format!("{field:?}"));
        for field in found {
            if !targets.contains(field) {
                targets.push(field.clone());
            }
        }
    }

    /// `project`'s, with each text that is as it was read before, on a track that is, kept as it is:
    /// this very reading where they all are.
    pub fn rebuild(&self, project: &Project) -> Self {
        let definitions = &project.definitions;
        let clips = project.tracks.iter().flat_map(|track| {
            let clips = track.slots.iter().filter_map(|slot| slot.clip.as_ref());
            clips.map(move |clip| (track, clip))
        });
        let (mut all, mut kept) = (HashMap::new(), 0);
        for (track, clip) in clips.filter(|(_, clip)| !clip.script.is_empty()) {
            let held = self.get(clip.id).filter(|read| read.text() == clip.script);
            let read = match held {
                Some(held) => Some(held.on(definitions, track)),
                None => Read::of(&clip.script, definitions, track),
            };
            let same = held.zip(read.as_ref()).is_some_and(|(a, b)| a.same(b));
            kept += usize::from(same);
            all.extend(read.map(|read| (clip.id, read)));
        }
        let had = self.0.as_ref().map_or(0, |held| held.len());
        if kept == all.len() && kept == had {
            return self.clone();
        }
        Self((!all.is_empty()).then(|| Arc::new(all)))
    }
}

#[cfg(test)]
impl FromIterator<(ClipId, Arc<Playable>)> for Programs {
    fn from_iter<I: IntoIterator<Item = (ClipId, Arc<Playable>)>>(programs: I) -> Self {
        let plays = |(clip, playable)| (clip, Read::Plays(playable));
        let programs: HashMap<_, _> = programs.into_iter().map(plays).collect();
        Self((!programs.is_empty()).then(|| Arc::new(programs)))
    }
}
