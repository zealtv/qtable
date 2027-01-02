//! The controls a clip's text names, found on its track: looked up where the text is read, so that
//! neither the scheduler nor the scripts' thread looks for a name. A control reads the same in a row's
//! marks and in its messages: what the track's Surface would send then, or where the track has no such
//! control, two of the name or one of another kind, the default that the text's own `control` line gives. A
//! control on another scale is read as it is (decided 2027-01-01). The user is told of each once.
use super::programs::Playable;
use super::{ScriptTrouble, Unfit};
use crate::model::{
    Definitions, FieldRef, FieldType, OscArgument, ReadValue, Reference, ReferenceError, Track,
};
use crate::scheduler::references::WorkedRead;
use crate::scheduler::values::Values;
use crate::script::{Program, Unlike};
use std::mem::discriminant;
use std::time::Instant;

/// One of `Program::reads`, as its track has it.
#[derive(PartialEq)]
pub(super) struct Found {
    read: Result<WorkedRead, Unfit>,
    default: Option<OscArgument>,
    /// How its scale differs from the one the text gives.
    scale: Option<Unlike>,
    /// What a setter of the text writes, if one does.
    target: Option<FieldRef>,
}

impl Found {
    pub fn all(program: &dyn Program, definitions: &Definitions, track: &Track) -> Vec<Self> {
        let named = program.reads().iter().map(|named| {
            let line = named.control.map(usize::from);
            let line = line.and_then(|line| program.controls().get(line));
            let field = named.name.field.as_ref().map(|field| &*field.0);
            let target = || track.resolve_setter(definitions, &named.name).ok();
            let mut sets = named.set;
            let unlike = line.and_then(|line| Unlike::of(track, definitions, line));
            let (read, scale) = match unlike {
                Some(kind @ Unlike::Kind { .. }) => {
                    sets = false;
                    (Err(Unfit::Kind(kind)), None)
                }
                scale => {
                    let read = WorkedRead::of(track, definitions, &named.name);
                    (read.map_err(Unfit::Names), scale)
                }
            };
            Self {
                scale: scale.filter(|_| read.is_ok()),
                read,
                default: line.and_then(|line| line.default(field)),
                target: sets.then(target).flatten().map(|target| target.field),
            }
        });
        named.collect()
    }

    /// What there is to tell of it, which `reference` names. `lost`: it could be read until now.
    fn trouble(&self, reference: &Reference, lost: bool) -> Option<ScriptTrouble> {
        let why = match (&self.read, &self.scale) {
            (Ok(_), None) => return None,
            (Ok(_), Some(scale)) => {
                let (control, scale) = (reference.parameter.0.clone(), scale.clone());
                return Some(ScriptTrouble::Scale { control, scale });
            }
            (Err(why), _) => why.clone(),
        };
        let Some(default) = self.default.clone() else {
            let reference = reference.text();
            return Some(ScriptTrouble::Missing { reference, why });
        };
        // A track without the control plays the default, as the text means it to.
        let absent = matches!(
            why,
            Unfit::Names(ReferenceError::NoSurface | ReferenceError::NoParameter { .. })
        );
        (lost || !absent).then(|| ScriptTrouble::OnDefault {
            reference: reference.clone(),
            why,
            default,
        })
    }

    /// Whether what there is to tell of it is what there was to tell of `other`.
    fn alike(&self, other: &Self) -> bool {
        match (&self.read, &other.read) {
            (Ok(_), Ok(_)) => self.scale == other.scale,
            // Apart from the names there are on the track, which come and go.
            (Err(Unfit::Names(a)), Err(Unfit::Names(b))) => discriminant(a) == discriminant(b),
            (Err(a), Err(b)) => a == b,
            _ => false,
        }
    }

    fn standing(&self, values: &Values, musical: Instant) -> Option<ReadValue> {
        match &self.read {
            Ok(read) => Some(read.standing(values, musical)),
            Err(_) => self.default.clone().map(|value| ReadValue {
                ty: type_of(&value),
                value: Some(value),
            }),
        }
    }
}

fn type_of(value: &OscArgument) -> FieldType {
    match value {
        OscArgument::Int(_) => FieldType::Int,
        OscArgument::Float(_) => FieldType::Float,
        OscArgument::String(_) => FieldType::String,
        OscArgument::Bool(_) => FieldType::Bool,
        OscArgument::Colour(_) => FieldType::Colour,
    }
}

impl Playable {
    /// What `reference`, as the text spells it, gives at the musical instant `musical`. None where the
    /// track has no such control and the text gives it no default.
    pub(in crate::scheduler) fn read(
        &self,
        reference: &Reference,
        values: &Values,
        musical: Instant,
    ) -> Option<ReadValue> {
        let named = self.program.reads().iter();
        let at = named.into_iter().position(|n| n.name == *reference)?;
        self.found.get(at)?.standing(values, musical)
    }

    /// Every control at `musical`, in the order of `Program::reads`: what a stretch is asked with.
    pub(super) fn standing(&self, values: &Values, musical: Instant) -> Vec<Option<OscArgument>> {
        let found = self.found.iter();
        let value = |found: &Found| found.standing(values, musical)?.value;
        found.map(value).collect()
    }

    /// Whether it reads or sets a control at all.
    pub(super) fn names_any(&self) -> bool {
        !self.found.is_empty()
    }

    /// What there is to tell of the controls it names, but for what there was to tell of them in the reading
    /// it takes over from, `before`. A pad with a default is told of once, not for each way it goes.
    pub(super) fn troubles(&self, before: Option<&Self>) -> Vec<ScriptTrouble> {
        let found_before = |reference: &Reference| {
            let before = before?;
            let at = before.program.reads().iter();
            let at = at.into_iter().position(|n| n.name == *reference)?;
            before.found.get(at)
        };
        let (mut troubles, mut told) = (Vec::new(), Vec::new());
        for (named, found) in self.program.reads().iter().zip(&self.found) {
            let was = found_before(&named.name);
            if was.is_some_and(|was| found.alike(was)) {
                continue;
            }
            let lost = was.is_some_and(|was| was.read.is_ok());
            let Some(trouble) = found.trouble(&named.name, lost) else {
                continue;
            };
            if named.control.is_some() {
                if told.contains(&named.control) {
                    continue;
                }
                told.push(named.control);
            }
            troubles.push(trouble);
        }
        troubles
    }

    /// The controls its setters write. One of another kind than its text gives isn't written.
    pub(super) fn targets(&self) -> impl Iterator<Item = &FieldRef> {
        self.found.iter().filter_map(|found| found.target.as_ref())
    }
}
