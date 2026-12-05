//! Scene field commits: a draft's Enter message, and the field a message submits.
use super::Message;
use super::follow_edit::{self, Field, Owner};
use crate::app::App;
use crate::drafts::{DraftKey, SceneField};
use qtable_engine::model::SceneId;

/// Commits a draft of one of the scene's fields through its Enter message.
pub(crate) fn commit(app: &mut App, scene: SceneId, field: SceneField, value: String) {
    let message = match field {
        SceneField::Name => Message::SceneName(scene, value),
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
        _ => return None,
    };
    Some(DraftKey::scene(*scene, field))
}
