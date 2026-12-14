//! Scene field commits: a draft's Enter message, the field a message submits, and the Tempo and
//! Signature fields' parsing.
use super::Message;
use super::follow_edit::{self, Field, Owner};
use crate::app::App;
use crate::drafts::{DraftKey, SceneField};
use qtable_engine::edit::ProjectEdit;
use qtable_engine::model::{SceneId, Tempo, TimeSignature};

/// Commits a draft of one of the scene's fields through its Enter message.
pub(crate) fn commit(app: &mut App, scene: SceneId, field: SceneField, value: String) {
    let message = match field {
        SceneField::Name => Message::SceneName(scene, value),
        SceneField::Tempo => Message::SceneTempo(scene, value),
        SceneField::Signature => Message::SceneSignature(scene, value),
        SceneField::FollowTime => commit_follow(scene, Field::Time, value),
        SceneField::ChanceA => commit_follow(scene, Field::Chance(true), value),
        SceneField::ChanceB => commit_follow(scene, Field::Chance(false), value),
        SceneField::PercentA => commit_follow(scene, Field::Percent(true), value),
        SceneField::PercentB => commit_follow(scene, Field::Percent(false), value),
    };
    crate::inspector_update::handle_inspector(app, message);
}

fn commit_follow(scene: SceneId, field: Field, value: String) -> Message {
    follow_edit::commit_message(Owner::Scene(scene), field, value)
}

/// The scene field an inspector message submits.
pub(crate) fn submitted(message: &Message) -> Option<DraftKey> {
    let (scene, field) = match message {
        Message::SceneName(id, _) => (id, SceneField::Name),
        Message::SceneTempo(id, _) => (id, SceneField::Tempo),
        Message::SceneSignature(id, _) => (id, SceneField::Signature),
        _ => return None,
    };
    Some(DraftKey::scene(*scene, field))
}

const TEMPO_HELP: &str = "Enter a tempo in BPM, or leave it empty";
const SIGNATURE_HELP: &str =
    "Enter a signature such as 7/8 (1 to 99 over 1, 2, 4, 8 or 16), or leave it empty";

/// The Tempo field's text: empty for none, any positive tempo as the transport takes.
pub(crate) fn parse_tempo(text: &str) -> Result<Option<Tempo>, &'static str> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    crate::fields::parse_tempo(text)
        .ok()
        .and_then(|bpm| Tempo::new(bpm).ok())
        .map(Some)
        .ok_or(TEMPO_HELP)
}

/// The Signature field's text, `7/8`: empty for none, within a scene's range.
pub(crate) fn parse_signature(text: &str) -> Result<Option<TimeSignature>, &'static str> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    let (numerator, denominator) = text.split_once('/').ok_or(SIGNATURE_HELP)?;
    let number = |part: &str| part.trim().parse::<u16>().map_err(|_| SIGNATURE_HELP);
    let signature =
        TimeSignature::new(number(numerator)?, number(denominator)?).map_err(|_| SIGNATURE_HELP)?;
    signature
        .check_transport_range()
        .map_err(|_| SIGNATURE_HELP)?;
    Ok(Some(signature))
}

/// The field's text for a scene's tempo, or empty.
pub(crate) fn tempo_text(tempo: Option<Tempo>) -> String {
    tempo.map_or_else(String::new, |t| crate::fields::format_tempo(t.bpm()))
}

/// The field's text for a scene's signature, `7/8`, or empty.
pub(crate) fn signature_text(signature: Option<TimeSignature>) -> String {
    signature.map_or_else(String::new, |s| {
        format!("{}/{}", s.numerator(), s.denominator())
    })
}

/// Submit the Tempo field: an edit when it parses, the field marked with why when it doesn't.
pub(crate) fn submit_tempo(app: &mut App, scene: SceneId, text: &str) {
    let key = DraftKey::scene(scene, SceneField::Tempo);
    match parse_tempo(text) {
        Ok(tempo) => crate::inspector_update::execute_inspector_edit(
            app,
            key,
            ProjectEdit::SetSceneTempo { scene, tempo },
        ),
        Err(help) => {
            app.drafts.errors.insert(key, help.into());
        }
    }
}

/// Submit the Signature field, as `submit_tempo` does.
pub(crate) fn submit_signature(app: &mut App, scene: SceneId, text: &str) {
    let key = DraftKey::scene(scene, SceneField::Signature);
    match parse_signature(text) {
        Ok(time_signature) => crate::inspector_update::execute_inspector_edit(
            app,
            key,
            ProjectEdit::SetSceneTimeSignature {
                scene,
                time_signature,
            },
        ),
        Err(help) => {
            app.drafts.errors.insert(key, help.into());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tempo_and_signature_fields_parse_empty_as_none_and_refuse_outside_the_range() {
        assert_eq!(parse_tempo("  "), Ok(None));
        assert_eq!(parse_tempo("90"), Ok(Some(Tempo::new(90.0).unwrap())));
        assert_eq!(parse_tempo("1200.5"), Ok(Some(Tempo::new(1200.5).unwrap())));
        assert_eq!(parse_tempo("0"), Err(TEMPO_HELP));
        assert_eq!(parse_tempo("fast"), Err(TEMPO_HELP));
        assert_eq!(parse_signature(""), Ok(None));
        assert_eq!(
            parse_signature(" 7 / 8 "),
            Ok(Some(TimeSignature::new(7, 8).unwrap()))
        );
        assert_eq!(
            parse_signature("99/16"),
            Ok(Some(TimeSignature::new(99, 16).unwrap()))
        );
        for refused in ["7/32", "100/4", "0/4", "7/6", "7", "7/8/2", "a/b"] {
            assert_eq!(parse_signature(refused), Err(SIGNATURE_HELP), "{refused}");
        }
        assert_eq!(signature_text(parse_signature("5/4").unwrap()), "5/4");
        assert_eq!(tempo_text(None), "");
    }
}
