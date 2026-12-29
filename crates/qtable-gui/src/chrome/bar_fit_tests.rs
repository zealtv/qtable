//! A narrow window drops the Control Bar's and the status bar's groups whole, in priority
//! order, through the window's real layout, and brings them back in reverse as it widens.
use crate::app::App;
use crate::control_focus::{ControlOwner, View};
use crate::drafts::{ControlId, DraftKey};
use iced::advanced::{Layout, layout, widget::Tree};
use iced::{Rectangle, Size};
use qtable_engine::engine::Engine;

fn app() -> App {
    App::new(
        Engine::new(crate::files::new_project()).unwrap(),
        "120".into(),
        None,
    )
}

/// The window's least width (`main.rs`).
const LEAST: f32 = 480.0;

/// The Control Bar's controls the whole window shows at `width`.
fn control_bar(app: &App, width: f32) -> Vec<(ControlId, Rectangle)> {
    let mut view = crate::view::view(app);
    crate::control_focus::test_registry::rectangles_in(&mut view, Size::new(width, 800.0))
        .into_iter()
        .filter(|(id, _)| id.view() == View::ControlBar)
        .collect()
}

fn action(name: &'static str) -> ControlId {
    ControlId::action(View::ControlBar, name, ControlOwner::Song)
}

#[test]
fn a_narrow_window_drops_the_control_bars_groups_whole_in_order() {
    let app = app();
    // First to leave first (decided 2026-12-16).
    let leaving = [
        action("draw-mode"),
        action("key-map"),
        action("midi-map"),
        action("Save As"),
        action("settings"),
        action("New"),
        action("Open"),
        action("Save"),
        // Unlit: nothing is overridden in a new set.
        action("re-enable-automation"),
    ];
    let staying = [
        action("Play"),
        action("Stop"),
        ControlId::field(View::ControlBar, DraftKey::Tempo),
        ControlId::field(View::ControlBar, DraftKey::SignatureNumerator),
        ControlId::field(View::ControlBar, DraftKey::SignatureDenominator),
        action("global-quantisation"),
    ];
    let wide = control_bar(&app, 1600.0);
    for id in leaving.iter().chain(&staying) {
        assert!(wide.iter().any(|(seen, _)| seen == id), "{id:?} at 1600");
    }
    // The widest window each control is gone from, sweeping down to the least width.
    let mut gone_below: Vec<Option<f32>> = vec![None; leaving.len()];
    let mut width = 1600.0;
    while width >= LEAST {
        let shown = control_bar(&app, width);
        for (index, id) in leaving.iter().enumerate() {
            let present = shown.iter().any(|(seen, _)| seen == id);
            match (present, gone_below[index]) {
                (false, None) => gone_below[index] = Some(width),
                (true, Some(gone)) => panic!("{id:?} came back at {width} after leaving at {gone}"),
                _ => {}
            }
        }
        for id in &staying {
            assert!(
                shown.iter().any(|(seen, _)| seen == id),
                "{id:?} stays at {width}"
            );
        }
        for (id, rect) in &shown {
            assert!(
                rect.x >= 0.0 && rect.x + rect.width <= width + 0.01,
                "{id:?} inside the window at {width}: {rect:?}"
            );
        }
        width -= 4.0;
    }
    let gone: Vec<f32> = gone_below
        .iter()
        .zip(&leaving)
        .map(|(gone, id)| gone.unwrap_or_else(|| panic!("{id:?} leaves above {LEAST}")))
        .collect();
    assert!(
        gone.windows(2).all(|pair| pair[0] > pair[1]),
        "they leave one at a time in order: {gone:?}"
    );
}

#[test]
fn lit_re_enable_automation_never_leaves() {
    use qtable_engine::scheduler::{AutomationState, AutomationValue};
    let mut app = app();
    let re_enable = action("re-enable-automation");
    let present = |app: &App| {
        control_bar(app, LEAST)
            .iter()
            .any(|(id, _)| *id == re_enable)
    };
    assert!(!present(&app), "unlit, it has gone by the least width");
    // A manual change has overridden an envelope: it lights, and stays.
    app.snapshot.automation = vec![AutomationValue {
        field: qtable_engine::model::FieldRef::probe_level(app.project().tracks[0].id),
        value: 0.5,
        state: AutomationState::Overridden,
        clip: None,
    }];
    assert!(crate::transport::any_overridden(&app));
    assert!(present(&app), "lit, it stays at the least width");
}

/// The status bar's items at `width`, laid out as the window lays it out: info, the message
/// with its space, the Clip View toggle and selector, the Device View toggle, the track's name,
/// the device selector and the mixer icon. A hidden item is None.
fn status_bar(app: &App, width: f32) -> Vec<Option<Rectangle>> {
    let renderer = crate::grid::test_renderer();
    let switch = crate::detail_switch::slots(app);
    let mut widget = crate::status::view(
        &app.status,
        app.chrome,
        app.project(),
        app.controls(),
        app.theme,
        &switch,
    );
    let mut tree = Tree::new(widget.as_widget());
    let node = widget.as_widget_mut().layout(
        &mut tree,
        &renderer,
        &layout::Limits::new(Size::ZERO, Size::new(width, 24.0)),
    );
    let strip = Layout::new(&node).children().next().unwrap();
    strip
        .children()
        .map(|item| (item.bounds().size() != Size::ZERO).then(|| item.bounds()))
        .collect()
}

#[test]
fn a_narrow_status_bar_drops_the_track_name_first_and_keeps_the_switches() {
    let mut app = app();
    let track = app.project().tracks[0].id;
    let _ = crate::update::update(
        &mut app,
        crate::messages::Message::Grid(crate::grid::Action::SelectTrack(track, false)),
    );
    let wide = status_bar(&app, 1200.0);
    assert_eq!(wide.len(), 8);
    assert!(wide.iter().all(Option::is_some), "{wide:?}");
    let name = 5;
    let mut width = 1200.0;
    let mut name_left = None;
    while width >= 200.0 {
        let bar = status_bar(&app, width);
        for (index, item) in bar.iter().enumerate() {
            if index != name {
                let item = item.unwrap_or_else(|| panic!("item {index} stays at {width}"));
                if index != 1 {
                    assert_eq!(item.width, wide[index].unwrap().width, "{index} at {width}");
                }
            }
        }
        match (bar[name], name_left) {
            (None, None) => name_left = Some(width),
            (Some(_), Some(left)) => panic!("the name came back at {width} after {left}"),
            (Some(_), None) => {
                // While the name shows, the message and its space keep their least.
                assert!(bar[1].unwrap().width >= 96.0 - 0.01, "at {width}: {bar:?}");
            }
            _ => {}
        }
        width -= 2.0;
    }
    let left = name_left.expect("the name leaves a narrow bar");
    assert!((200.0..1200.0).contains(&left));
    // The window's least width still holds the name.
    assert!(status_bar(&app, LEAST)[name].is_some());
}
