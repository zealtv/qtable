//! Session grid and Detail View content inside the window regions.
use crate::app::App;
use crate::drafts::{ClipField, DraftKey};
use crate::messages::Message;
use crate::{chrome, grid, inspector, inspector_panel};
use iced::Element;
use qtable_engine::model::TrackId;

pub(crate) fn view(app: &App) -> Element<'_, Message> {
    app.browser.geometry.borrow_mut().outdate();
    let grid = grid::view_with_outputs(
        app.project(),
        &app.snapshot,
        grid::ViewState {
            theme: app.theme,
            selected: app.selection.clip,
            selected_clips: app.selection.selected_clips(app.project()),
            ghost: app.selection.ghost_clip,
            owner: app.selection.owner,
            cell: app.selection.cell,
            selected_scene: app.selection.scene,
            selected_scenes: &app.selection.scenes.members,
            selected_tracks: &app.selection.tracks,
            shift_down: app.selection.shift_down,
            scene_stop: app.scene_stop_feedback.rows(
                app.project(),
                &app.snapshot,
                std::time::Instant::now(),
            ),
            blink_on: grid::blink_phase(app.tick_count),
            moved: crate::modulation_marks::tracks(app),
            revision: app.project_revision(),
        },
        &app.grid_layout,
        crate::outputs::width(app),
        grid::Extras {
            header_gestures: app.header_gestures.clone(),
            map_mode: app.map_mode.on,
            rows: app.chrome.rows(),
            device_geometry: Some(app.browser.geometry.clone()),
            device_drag: app.device_drag.as_ref(),
            band_cell: Some(crate::strip_rows::cells(app)),
            rename: crate::clip_actions::rename_editor(app),
            name_editor: crate::header_actions::rename_editor(app),
            focused: app.control_focus.current(),
            select_on_launch: app.remote.select_on_launch(),
            scene_viewport: Some(app.scene_follow.viewport()),
        },
    );
    use crate::detail_switch::{View, shows};
    let detail = Detail {
        clip: shows(app, View::Clip).then(|| clip_view(app)),
        devices: shows(app, View::Devices).then(|| device_view(app)),
    };
    let window = crate::control::map_layer::map_layer(
        chrome::view(app, grid, detail),
        app.map_mode.on,
        app.theme,
        crate::map_mode::ink(app),
        crate::map_mode::marks(app),
        crate::sidebar::modulation::framed(app),
        crate::sidebar::modulation::adds(app),
        |hit, modifiers| {
            if !app.map_mode.on {
                return crate::sidebar::modulation::picked(app, hit, modifiers);
            }
            let pick = crate::map_mode::Action::Pick(hit.control()?.clone());
            Some(Message::Map(pick))
        },
        crate::sidebar::modulation::pressed,
    );
    keyed(
        app,
        crate::browser::ghost(app, crate::overlay::view(app, window)),
    )
}

/// `window` behind the gate that decides which control a key goes to.
pub(crate) fn keyed<'a>(app: &'a App, window: Element<'a, Message>) -> Element<'a, Message> {
    let selected = app.control_focus.current();
    let (over, left) = match selected {
        Some(control) if crate::device_chain::typed_value::is_under(app, control) => {
            (Some(control), None)
        }
        other => (None, other),
    };
    crate::control::key_gate::key_gate(
        window,
        |key, modified_key, modifiers, pressed| {
            crate::map_mode::keys::captures(app, key, modified_key, modifiers, pressed)
        },
        Message::MappedKey,
        !crate::menu_keys::is_open(app),
        over.map(|control| {
            let typed = move |text: &str| Message::NumberTyped(control, text.into());
            Box::new(typed) as Box<dyn Fn(&str) -> Message>
        }),
        left.map(Message::ControlLeft),
        app.header_gestures.pointer.clone(),
        // The first click on a clip or a scene may show a taller Clip View.
        Some(iced::widget::Id::new(crate::grid::SCENE_ROWS)),
    )
}

/// The Detail View's two views, each present while it shows.
pub(crate) struct Detail<'a> {
    pub clip: Option<Element<'a, Message>>,
    pub devices: Option<Element<'a, Message>>,
}

/// Clip View: the selected clip (or the last one), or the selected scene.
pub(crate) fn clip_view(app: &App) -> Element<'_, Message> {
    let layout = match crate::detail_switch::clip_tab(app) {
        inspector_panel::Tab::Scene => inspector::scene_view(
            app.project(),
            app.selection.scene,
            app.snapshot.scene_follow,
            &app.drafts.values,
            &app.drafts.errors,
            &app.detail_layout,
            app.controls(),
        )
        .map(Message::Inspector),
        _ => inspector::view(
            app.project(),
            crate::detail_switch::shown_clip(app).map(|s| (s.track, s.slot)),
            (&app.drafts.values, &app.drafts.errors),
            (&app.clip_view, &app.detail_layout),
            app.controls(),
            app.remote.show_other_envelopes(),
            crate::script_tab::Shown {
                state: &app.scripts,
                covered: app.overlay.is_some(),
                blink_on: grid::blink_phase(app.tick_count),
                highlight: app.remote.highlight_script(),
                told: app.chrome.info_open,
            },
        )
        .map(Message::Inspector),
    };
    layout.view(app.theme, Message::Info)
}

/// Device View: the chain of the selected track, output or Main.
pub(crate) fn device_view(app: &App) -> Element<'_, Message> {
    let layout = match crate::detail_switch::device_tab(app) {
        inspector_panel::Tab::Output => crate::output_detail::view(app),
        inspector_panel::Tab::Main => crate::main_detail::view(app),
        _ => crate::track_detail::view(app),
    };
    layout.view(app.theme, Message::Info)
}

/// The view on the selection's side, for tests that look at one view.
#[cfg(test)]
pub(crate) fn detail_view(app: &App) -> Element<'_, Message> {
    match crate::detail_switch::view_of(app.selection.inspector_tab) {
        crate::detail_switch::View::Clip => clip_view(app),
        crate::detail_switch::View::Devices => device_view(app),
    }
}

/// Draft key for the Clip name field of one slot.
pub(crate) fn clip_name_key(track: TrackId, slot: usize) -> DraftKey {
    inspector::field_key(track, slot, ClipField::Name)
}

/// What a name field shows: the typed draft when one exists (even an empty one, so the
/// field can be cleared and retyped), otherwise the model's current name.
pub(crate) fn name_field_value(
    drafts: &std::collections::HashMap<DraftKey, String>,
    key: &DraftKey,
    model_name: &str,
) -> String {
    drafts
        .get(key)
        .cloned()
        .unwrap_or_else(|| model_name.to_owned())
}
