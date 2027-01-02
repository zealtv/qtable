//! What the user is told of a script as it plays, in the words every client shows.
use crate::model::{ClipId, OscArgument, Project, Reference, ReferenceError, TrackId};
use crate::scheduler::Voice;
use crate::scheduler::references::why_shown;
use crate::script::{Mistake, Unlike};

/// What went wrong with a clip's script, said once a launch, and another scale once for the clip.
#[derive(Clone, Debug, PartialEq)]
pub struct ScriptNote {
    pub track: TrackId,
    pub clip: ClipId,
    /// What the clip shows for a name (`Clip::label`).
    pub clip_name: String,
    pub trouble: ScriptTrouble,
}

/// Why a script can't read a control of its track.
#[derive(Clone, Debug, PartialEq)]
pub enum Unfit {
    /// Its name names none there, or none alone.
    Names(ReferenceError),
    /// It is another kind than its `control` line gives.
    Kind(Unlike),
}

#[derive(Clone, Debug, PartialEq)]
pub enum ScriptTrouble {
    /// Its text has this mistake, so that the launch plays none of it.
    Mistake(Mistake),
    /// It names this control, which the clip's track hasn't got and the text gives no default.
    Missing { reference: String, why: Unfit },
    /// It can't read this control, and plays on with the default its text gives.
    OnDefault {
        reference: Reference,
        why: Unfit,
        default: OscArgument,
    },
    /// The control runs over another range than its text gives. It is read as it is.
    Scale { control: String, scale: Unlike },
    /// The line `line` of its text sent or set nothing, for what `reference` gave.
    Skipped {
        line: u16,
        reference: String,
        why: ReferenceError,
    },
    /// It sets this control, which a lane of its clip has: its sets do nothing.
    Lane { control: String },
    /// It asked for more than it may send, or where `by_set` more than the set's scripts may between them,
    /// and this many messages and sets were dropped in the second after.
    TooMany { dropped: u32, by_set: bool },
    /// It failed as it ran.
    Failed,
    /// It gave no answer for a second.
    NoAnswer,
}

/// A control's default as its line writes it.
fn written(value: &OscArgument) -> String {
    match value {
        OscArgument::Int(value) => value.to_string(),
        OscArgument::Float(value) => value.to_string(),
        OscArgument::Bool(on) => (if *on { "on" } else { "off" }).into(),
        OscArgument::String(text) => text.to_string(),
        // No line gives one.
        OscArgument::Colour(_) => "its default".into(),
    }
}

impl ScriptNote {
    #[cold]
    pub(in crate::scheduler) fn of(
        project: &Project,
        voice: &Voice,
        trouble: ScriptTrouble,
    ) -> Option<Self> {
        let clip = project.clip(voice.track, voice.slot)?;
        Some(Self {
            track: voice.track,
            clip: clip.id,
            clip_name: clip.label().into_owned(),
            trouble,
        })
    }

    /// "Clip 'Hats': its script failed and stopped; launch the clip again to restart it".
    pub fn text(&self) -> String {
        let name = &self.clip_name;
        let what = match &self.trouble {
            ScriptTrouble::Mistake(Mistake { at, said }) => {
                let line = at.line;
                return format!("Clip '{name}': its script doesn't play, for line {line}: {said}");
            }
            ScriptTrouble::Missing { reference, why } => {
                let why = match why {
                    Unfit::Names(why) => why_shown(reference, why),
                    Unfit::Kind(unlike) => unlike.text(reference),
                };
                return format!("Clip '{name}': its script finds {why}");
            }
            ScriptTrouble::OnDefault {
                reference,
                why,
                default,
            } => {
                let default = written(default);
                return match why {
                    Unfit::Names(why) => {
                        let why = why_shown(&reference.text(), why);
                        format!("Clip '{name}': {why}; this script plays on with {default}")
                    }
                    Unfit::Kind(unlike) => {
                        let unlike = unlike.text(&reference.parameter.0);
                        format!("Clip '{name}': {unlike}, and plays on with {default}")
                    }
                };
            }
            ScriptTrouble::Scale { control, scale } => {
                return format!("Clip '{name}': {}", scale.text(control));
            }
            ScriptTrouble::Lane { control } => {
                return format!(
                    "Clip '{name}': its envelope drives {control}; what its script sets there does nothing"
                );
            }
            ScriptTrouble::TooMany { dropped, by_set } => {
                let (who, whose) = match by_set {
                    false => ("its script asks", ""),
                    true => ("the set's scripts between them ask", " of this one's"),
                };
                let were = if *dropped == 1 { "was" } else { "were" };
                return format!(
                    "Clip '{name}': {who} for more than 1,000 messages a second; {dropped}{whose} \
                     {were} dropped, the lower lines first"
                );
            }
            ScriptTrouble::Skipped {
                line,
                reference,
                why,
            } => {
                let why = why_shown(reference, why);
                return format!("Clip '{name}' skipped line {line} of its script: {why}");
            }
            ScriptTrouble::Failed => "its script failed and stopped",
            ScriptTrouble::NoAnswer => "its script gave no answer for a second and was stopped",
        };
        format!("Clip '{name}': {what}; launch the clip again to restart it")
    }
}
