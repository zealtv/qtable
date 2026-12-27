//! Scene properties supply the shared frame and the same follow layout as Clip, after the
//! scene's Tempo and Signature (LOM `Scene.tempo`, `time_signature_numerator`/`_denominator`).
use super::clip_panel_update::percent_b;
use super::follow_controls::FollowControls;
use super::follow_edit::Owner;
use super::musical_time::{format_duration, format_remaining};
use super::{Message, choices::action_pair, scene_key};
use crate::control::{Number, Readout, SizeRole, State, Text, TimeField, Toggle};
use crate::control_focus::{ControlOwner, View};
use crate::detail_layout::{self, Header, Layout, Section};
use crate::drafts::{Control, ControlId, Controls, DraftKey, SceneField};
use crate::info::{Help, Id};
use crate::inspector_panel::Tab;
use iced::widget::{column, row};
use qtable_engine::engine::SceneFollowProgress;
use qtable_engine::model::{Project, SceneId};
use std::collections::HashMap;

pub fn scene_view(
    project: &Project,
    selected: Option<SceneId>,
    follow: Option<SceneFollowProgress>,
    drafts: &HashMap<DraftKey, String>,
    errors: &HashMap<DraftKey, String>,
    state: &detail_layout::State,
    controls: Controls<'_>,
) -> Layout<'static, Message> {
    let theme = controls.theme();
    let Some(scene) = selected.and_then(|id| project.scenes.iter().find(|s| s.id == id)) else {
        return Layout::empty(&theme, "Select a scene to inspect it.");
    };
    let id = scene.id;
    let owner = Owner::Scene(id);
    let name_key = scene_key(id, SceneField::Name);
    let time_key = scene_key(id, SceneField::FollowTime);
    let value = |key, model: String| drafts.get(&key).cloned().unwrap_or(model);
    let name = value(name_key, scene.name.clone());
    let time = value(
        time_key,
        format_duration(scene.follow_actions.time, project.time_signature),
    );
    let number = |key, role, help| {
        let kind = Number::new("").adjust_text(crate::control::adjustment::percent);
        Control::new(ControlId::field(View::Scene, key), help, kind)
            .role(role)
            .invalid(errors.contains_key(&key))
    };
    // Tempo and Signature, as two equal columns: an empty field sets none.
    let launch_field = |key: DraftKey, help, text: String, submit: Message| {
        controls.text(
            Control::new(
                ControlId::field(View::Scene, key),
                help,
                Text {
                    placeholder: "None".into(),
                },
            )
            .role(SizeRole::Fill)
            .invalid(errors.contains_key(&key)),
            &text,
            move |text| Message::SceneDraft(key, text),
            submit,
        )
    };
    let tempo_key = scene_key(id, SceneField::Tempo);
    let tempo = value(tempo_key, super::scene_update::tempo_text(scene.tempo));
    let signature_key = scene_key(id, SceneField::Signature);
    let signature = value(
        signature_key,
        super::scene_update::signature_text(scene.time_signature),
    );
    let transport = row![
        controls.labelled(
            "Tempo",
            State::default(),
            launch_field(
                tempo_key,
                Id::SceneTempo,
                tempo.clone(),
                Message::SceneTempo(id, tempo)
            ),
        ),
        controls.labelled(
            "Signature",
            State::default(),
            launch_field(
                signature_key,
                Id::SceneSignature,
                signature.clone(),
                Message::SceneSignature(id, signature)
            ),
        ),
    ]
    .spacing(crate::style::detail::CONTROL_GAP);
    let actions = &scene.follow_actions.actions;
    let b = percent_b(actions.chance_a, actions.chance_b);
    let chance = |a| {
        let key = scene_key(
            id,
            if a {
                SceneField::PercentA
            } else {
                SceneField::PercentB
            },
        );
        let percent = b.map(|b| if a { 100 - b } else { b }).unwrap_or(0);
        let value = value(key, format!("{percent} %"));
        controls.number(
            number(key, SizeRole::Tag, Id::FollowChance),
            &value,
            move |text| Message::SceneDraft(key, text),
            Message::FollowPercent(owner, a, value.clone()),
            None,
        )
    };
    let remaining = follow
        .filter(|follow| follow.scene == id)
        .map(|follow| format_remaining(follow.remaining, project.time_signature));
    let follow = FollowControls {
        theme,
        toggle: controls.toggle(
            Control::new(
                ControlId::action(View::Scene, "follow-action", ControlOwner::Scene(id)),
                Id::FollowEnabled,
                Toggle {
                    label: "Follow Action".into(),
                },
            )
            .role(SizeRole::Fill)
            .lit(actions.enabled),
            Message::FollowEnabled(owner, !actions.enabled),
        ),
        actions: action_pair(
            project,
            (controls, View::Scene, ControlOwner::Scene(id)),
            (actions.action_a, actions.action_b),
            move |choice| choice.to_message(owner, true),
            move |choice| choice.to_message(owner, false),
        ),
        chances: [chance(true), chance(false)],
        percentage_b: b,
        on_split: Box::new(move |b| Message::FollowSplit(owner, b.round() as u8)),
        // Follow Action Time and the time left, as two equal columns. The readout stays in
        // place, empty and dimmed, while this scene's follow action isn't pending.
        timing: crate::style::detail::pair(
            controls.labelled(
                "Follow Action Time",
                State::default(),
                controls.time_field(
                    Control::new(
                        ControlId::field(View::Scene, time_key),
                        Id::SceneFollowTime,
                        TimeField::duration(project.time_signature),
                    )
                    .role(SizeRole::Fill)
                    .invalid(errors.contains_key(&time_key)),
                    &time,
                    move |text| Message::SceneDraft(time_key, text),
                    Message::FollowTime(owner, time.clone()),
                ),
            ),
            controls.labelled(
                "Remaining",
                State {
                    enabled: remaining.is_some(),
                    ..State::default()
                },
                controls.readout_box(
                    Control::new(
                        ControlId::action(View::Scene, "follow-remaining", ControlOwner::Scene(id)),
                        Id::SceneFollowRemaining,
                        Readout::right(),
                    )
                    .enabled(remaining.is_some()),
                    remaining.unwrap_or_default(),
                ),
            ),
        )
        .into(),
    }
    .view(Message::Info);
    // The name sits on the title's colour, as the Clip title's does: plain text that edits on
    // rename, with the validation border only while its draft is rejected.
    let title_colour = theme.selection_background;
    let name_invalid = errors.contains_key(&name_key);
    Layout {
        header: Header {
            colour: title_colour,
            content: controls.wrap(
                ControlId::field(View::Scene, name_key),
                name_invalid,
                crate::style::input(&theme, "Scene name", &name)
                    .id(name_key.input_id())
                    .on_input(move |text| Message::SceneDraft(name_key, text))
                    .on_submit_text(move |text| Message::SceneName(id, text.to_owned()))
                    .on_enter(Message::FieldEntered)
                    .size(crate::style::detail::HEADER_SIZE)
                    .font(iced::Font {
                        weight: iced::font::Weight::Semibold,
                        ..Default::default()
                    })
                    .style(move |_, status| {
                        super::clip_panels::title_name_style(
                            &theme,
                            title_colour,
                            name_invalid,
                            status,
                        )
                    })
                    .info(Id::SceneName, Message::Info),
            ),
        },
        leading: None,
        sections: vec![Section {
            id: detail_layout::LAUNCH,
            title: "Launch",
            icon: Some(super::clip_panels::section_icon(theme, true)),
            expanded: state.expanded(Tab::Scene, detail_layout::LAUNCH),
            on_toggle: Message::ToggleSection(Tab::Scene, detail_layout::LAUNCH),
            help: Id::SceneLaunchSection,
            body: column![transport, follow]
                .spacing(crate::style::detail::CONTROL_GAP)
                .into(),
        }],
        content: None,
    }
}
