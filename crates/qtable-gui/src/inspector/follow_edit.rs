//! Follow-action edits for a clip or a scene: one read-modify-write path, one message per field.
//! Clip and scene settings share their `FollowActions`; the clip adds Linked and the
//! multiplier. Every edit runs through the one edit runner (`edit_actions::run_edit_report`),
//! keyed by the field's draft where the field has one.
use super::Message;
use crate::app::App;
use crate::drafts::{ClipField, DraftKey, SceneField};
use qtable_engine::edit::{EditReport, ProjectEdit};
use qtable_engine::engine::Command;
use qtable_engine::model::{
    BeatTime, ClipFollowActions, FollowActions, SceneFollowActions, SceneId, TrackId,
};

/// What a follow-action edit belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Owner {
    Clip(TrackId, usize),
    Scene(SceneId),
}

/// A follow-action field that both owners have and that holds a typed draft.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Field {
    Time,
    Chance(bool),
    Percent(bool),
}

impl Owner {
    pub(crate) fn key(self, field: Field) -> DraftKey {
        match self {
            Self::Clip(track, slot) => DraftKey::clip(
                track,
                slot,
                match field {
                    Field::Time => ClipField::FollowTime,
                    Field::Chance(true) => ClipField::ChanceA,
                    Field::Chance(false) => ClipField::ChanceB,
                    Field::Percent(true) => ClipField::PercentA,
                    Field::Percent(false) => ClipField::PercentB,
                },
            ),
            Self::Scene(scene) => DraftKey::scene(
                scene,
                match field {
                    Field::Time => SceneField::FollowTime,
                    Field::Chance(true) => SceneField::ChanceA,
                    Field::Chance(false) => SceneField::ChanceB,
                    Field::Percent(true) => SceneField::PercentA,
                    Field::Percent(false) => SceneField::PercentB,
                },
            ),
        }
    }
}

/// The stored follow-action settings of one owner, read for an edit and written back whole.
enum Settings {
    Clip(ClipFollowActions),
    Scene(SceneFollowActions),
}

impl Settings {
    fn actions(&mut self) -> &mut FollowActions {
        match self {
            Self::Clip(f) => &mut f.actions,
            Self::Scene(f) => &mut f.actions,
        }
    }

    fn set_time(&mut self, time: BeatTime) {
        match self {
            Self::Clip(f) => f.time = time,
            Self::Scene(f) => f.time = time,
        }
    }

    /// The clip-only settings (Linked, the multiplier); a scene has none.
    fn clip(&mut self) -> Option<&mut ClipFollowActions> {
        match self {
            Self::Clip(f) => Some(f),
            Self::Scene(_) => None,
        }
    }
}

fn read(app: &App, owner: Owner) -> Option<Settings> {
    match owner {
        Owner::Clip(track, slot) => app
            .project()
            .clip(track, slot)
            .map(|c| Settings::Clip(c.follow_actions.clone())),
        Owner::Scene(scene) => app
            .project()
            .scenes
            .iter()
            .find(|s| s.id == scene)
            .map(|s| Settings::Scene(s.follow_actions.clone())),
    }
}

/// Reads the owner's settings, applies `change` and stores them, the draft `key` (when the field
/// has one) forgotten on success and given the engine's error on rejection. Nothing happens when
/// the owner no longer exists.
fn edit(
    app: &mut App,
    owner: Owner,
    key: Option<DraftKey>,
    change: impl FnOnce(&mut Settings),
) -> Option<EditReport> {
    let mut settings = read(app, owner)?;
    change(&mut settings);
    let edit = match (owner, settings) {
        (Owner::Clip(track, slot), Settings::Clip(follow_actions)) => {
            ProjectEdit::SetClipFollowActions {
                track,
                slot,
                follow_actions,
            }
        }
        (Owner::Scene(scene), Settings::Scene(follow_actions)) => {
            ProjectEdit::SetSceneFollowActions {
                scene,
                follow_actions,
            }
        }
        _ => unreachable!("`read` returns the settings of the owner's own kind"),
    };
    crate::edit_actions::run_edit_report(app, Command::Edit(edit), key)
}

pub(crate) fn handle(app: &mut App, message: Message) -> Option<Message> {
    match message {
        Message::FollowEnabled(owner, enabled) => {
            edit(app, owner, None, |s| s.actions().enabled = enabled);
        }
        Message::FollowPick(owner, a, action) => {
            edit(app, owner, None, |s| {
                let actions = s.actions();
                if a {
                    actions.action_a = action
                } else {
                    actions.action_b = action
                }
            });
        }
        Message::FollowLinked(track, slot, linked) => {
            edit(app, Owner::Clip(track, slot), None, |s| {
                if let Some(clip) = s.clip() {
                    clip.linked = linked
                }
            });
        }
        Message::FollowTime(owner, text) => time(app, owner, &text),
        Message::FollowChance(owner, a, text) => chance(app, owner, a, &text),
        Message::Multiplier(track, slot, text) => multiplier(app, track, slot, &text),
        Message::FollowPercent(owner, a, text) => percent(app, owner, a, &text),
        Message::FollowSplit(owner, b) => set_percent(app, owner, b.min(100)),
        message => return Some(message),
    }
    None
}

fn time(app: &mut App, owner: Owner, text: &str) {
    let key = owner.key(Field::Time);
    match super::musical_time::parse_duration(text, app.project().time_signature) {
        Ok(time) if time > BeatTime::ZERO => {
            edit(app, owner, Some(key), |s| s.set_time(time));
        }
        _ => {
            app.drafts
                .errors
                .insert(key, "Enter a positive time in bars.beats.sixteenths".into());
        }
    }
}

fn chance(app: &mut App, owner: Owner, a: bool, text: &str) {
    let key = owner.key(Field::Chance(a));
    match text.parse::<u32>() {
        Ok(chance) => {
            edit(app, owner, Some(key), |s| {
                let actions = s.actions();
                if a {
                    actions.chance_a = chance
                } else {
                    actions.chance_b = chance
                }
            });
        }
        Err(_) => {
            app.drafts
                .errors
                .insert(key, "Enter a whole number from 0 to 4294967295".into());
        }
    }
}

fn multiplier(app: &mut App, track: TrackId, slot: usize, text: &str) {
    let key = DraftKey::clip(track, slot, ClipField::Multiplier);
    match super::musical_time::parse_multiplier(text) {
        Ok(multiplier) => {
            edit(app, Owner::Clip(track, slot), Some(key), |s| {
                if let Some(clip) = s.clip() {
                    clip.multiplier = multiplier
                }
            });
        }
        Err(error) => {
            app.drafts.errors.insert(key, error);
        }
    }
}

fn percent(app: &mut App, owner: Owner, a: bool, text: &str) {
    let key = owner.key(Field::Percent(a));
    // Displaying an existing arbitrary ratio must not normalize it on Enter.
    if !app.drafts.values.contains_key(&key) {
        return;
    }
    match text.trim().trim_end_matches('%').trim().parse::<u8>() {
        Ok(percent) if percent <= 100 => {
            set_percent(app, owner, if a { 100 - percent } else { percent })
        }
        _ => {
            app.drafts
                .errors
                .insert(key, "Enter a whole percentage from 0 to 100".into());
        }
    }
}

/// Stores the complementary weights for a B share of `b` per cent, and drops the stale drafts
/// of the weight and percentage fields once the project changed.
fn set_percent(app: &mut App, owner: Owner, b: u8) {
    let revision = app.project_revision();
    edit(app, owner, None, |s| {
        let actions = s.actions();
        actions.chance_a = u32::from(100 - b);
        actions.chance_b = u32::from(b);
    });
    if app.project_revision() != revision {
        for field in [
            Field::Percent(true),
            Field::Percent(false),
            Field::Chance(true),
            Field::Chance(false),
        ] {
            app.drafts.forget(owner.key(field));
        }
    }
}

/// The follow-action field an inspector message submits.
pub(crate) fn submitted(message: &Message) -> Option<DraftKey> {
    let (owner, field) = match message {
        Message::FollowTime(owner, _) => (*owner, Field::Time),
        Message::FollowChance(owner, a, _) => (*owner, Field::Chance(*a)),
        Message::FollowPercent(owner, a, _) => (*owner, Field::Percent(*a)),
        Message::Multiplier(track, slot, _) => {
            return Some(DraftKey::clip(*track, *slot, ClipField::Multiplier));
        }
        _ => return None,
    };
    Some(owner.key(field))
}

/// The Enter message that commits a draft of one of the owner's follow-action fields.
pub(crate) fn commit_message(owner: Owner, field: Field, value: String) -> Message {
    match field {
        Field::Time => Message::FollowTime(owner, value),
        Field::Chance(a) => Message::FollowChance(owner, a, value),
        Field::Percent(a) => Message::FollowPercent(owner, a, value),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use qtable_engine::model::FollowAction;

    /// An app with one clip in the first slot of the first track, and the first scene.
    fn app() -> (App, Owner, Owner) {
        let engine = qtable_engine::engine::Engine::new(crate::files::new_project()).unwrap();
        let mut app = App::new(engine, "120".into(), None);
        let track = app.project().tracks[0].id;
        crate::edit_actions::execute_edit(
            &mut app,
            Command::Edit(ProjectEdit::CreateClip {
                track,
                slot: 0,
                length: BeatTime(3840),
            }),
        );
        let scene = app.project().scenes[0].id;
        (app, Owner::Clip(track, 0), Owner::Scene(scene))
    }

    fn send(app: &mut App, message: Message) {
        let _ = crate::update::update(app, crate::messages::Message::Inspector(message));
    }

    fn stored(app: &App, owner: Owner) -> (FollowActions, BeatTime) {
        match read(app, owner).expect("owner exists") {
            Settings::Clip(f) => (f.actions, f.time),
            Settings::Scene(f) => (f.actions, f.time),
        }
    }

    #[test]
    fn every_field_edit_reaches_the_stored_settings_of_a_clip_and_of_a_scene() {
        let (mut app, clip, scene) = app();
        for owner in [clip, scene] {
            send(&mut app, Message::FollowEnabled(owner, true));
            send(
                &mut app,
                Message::FollowPick(owner, true, FollowAction::Stop),
            );
            send(
                &mut app,
                Message::FollowPick(owner, false, FollowAction::Next),
            );
            send(&mut app, Message::FollowChance(owner, true, "3".into()));
            send(&mut app, Message::FollowChance(owner, false, "7".into()));
            send(&mut app, Message::FollowTime(owner, "2. 1. 0".into()));
            let (actions, time) = stored(&app, owner);
            assert!(actions.enabled, "{owner:?}");
            assert_eq!(actions.action_a, FollowAction::Stop, "{owner:?}");
            assert_eq!(actions.action_b, FollowAction::Next, "{owner:?}");
            assert_eq!((actions.chance_a, actions.chance_b), (3, 7), "{owner:?}");
            assert_eq!(time, BeatTime(8640), "{owner:?}");
            send(&mut app, Message::FollowSplit(owner, 25));
            let (actions, _) = stored(&app, owner);
            assert_eq!((actions.chance_a, actions.chance_b), (75, 25), "{owner:?}");
        }
        // Editing one owner leaves the other as it was.
        send(
            &mut app,
            Message::FollowPick(scene, true, FollowAction::Last),
        );
        assert_eq!(stored(&app, clip).0.action_a, FollowAction::Stop);
    }

    #[test]
    fn a_rejected_chance_gives_the_clip_and_the_scene_the_same_error() {
        let (mut app, clip, scene) = app();
        let mut errors = Vec::new();
        for owner in [clip, scene] {
            let key = owner.key(Field::Chance(true));
            send(&mut app, Message::FollowChance(owner, true, "-1".into()));
            errors.push(app.drafts.errors[&key].clone());
        }
        assert_eq!(errors[0], errors[1]);
        assert_eq!(errors[0], "Enter a whole number from 0 to 4294967295");
    }

    #[test]
    fn a_rejected_time_gives_the_clip_and_the_scene_the_same_error_and_keeps_the_model() {
        let (mut app, clip, scene) = app();
        let mut errors = Vec::new();
        for owner in [clip, scene] {
            let before = stored(&app, owner).1;
            for text in ["0", "1/3", "abc"] {
                send(&mut app, Message::FollowTime(owner, text.into()));
            }
            assert_eq!(stored(&app, owner).1, before, "{owner:?}");
            errors.push(app.drafts.errors[&owner.key(Field::Time)].clone());
        }
        assert_eq!(errors[0], errors[1]);
    }

    #[test]
    fn enter_on_an_untouched_percentage_keeps_an_uneven_ratio_for_both_owners() {
        let (mut app, clip, scene) = app();
        for owner in [clip, scene] {
            send(&mut app, Message::FollowChance(owner, true, "2".into()));
            send(&mut app, Message::FollowChance(owner, false, "1".into()));
            let revision = app.project_revision();
            send(
                &mut app,
                Message::FollowPercent(owner, false, "33 %".into()),
            );
            let (actions, _) = stored(&app, owner);
            assert_eq!((actions.chance_a, actions.chance_b), (2, 1), "{owner:?}");
            assert_eq!(app.project_revision(), revision, "{owner:?}");
        }
    }

    #[test]
    fn clip_only_settings_change_only_that_setting() {
        let (mut app, clip, _) = app();
        let Owner::Clip(track, slot) = clip else {
            unreachable!()
        };
        send(&mut app, Message::FollowLinked(track, slot, false));
        send(&mut app, Message::Multiplier(track, slot, "1/2x".into()));
        let Some(Settings::Clip(f)) = read(&app, clip) else {
            panic!("clip settings")
        };
        assert!(!f.linked);
        assert_eq!(
            (f.multiplier.numerator(), f.multiplier.denominator()),
            (1, 2)
        );
        send(&mut app, Message::Multiplier(track, slot, "0".into()));
        assert!(app.drafts.errors.contains_key(&DraftKey::clip(
            track,
            slot,
            ClipField::Multiplier
        )));
    }

    #[test]
    fn messages_name_the_draft_they_submit_and_a_vanished_owner_changes_nothing() {
        let (mut app, clip, scene) = app();
        assert_eq!(
            submitted(&Message::FollowTime(scene, String::new())),
            Some(DraftKey::scene(
                match scene {
                    Owner::Scene(id) => id,
                    _ => unreachable!(),
                },
                SceneField::FollowTime
            ))
        );
        assert_eq!(submitted(&Message::FollowEnabled(clip, true)), None);
        let Owner::Clip(track, _) = clip else {
            unreachable!()
        };
        let revision = app.project_revision();
        send(
            &mut app,
            Message::FollowEnabled(Owner::Clip(track, 5), true),
        );
        assert_eq!(app.project_revision(), revision);
    }
}
