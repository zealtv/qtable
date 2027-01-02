use crate::{
    app::App,
    fields::format_tempo,
    messages::{FileMessage, Message},
    performance::tick_interval,
    update::update,
    view::view,
};
use iced::Subscription;
use qtable_engine::engine::Engine;
use std::sync::{Arc, Mutex};

mod app;
#[cfg(target_os = "macos")]
mod app_delegate;
mod block_lines;
mod browser;
mod capture;
mod chrome;
mod clip_actions;
mod clip_shortcuts;
mod completion;
mod context_menu;
mod control;
mod control_focus;
mod delay_fields;
mod detail_layout;
mod detail_switch;
mod device_chain;
mod dividers;
mod dock_icon;
mod drafts;
mod edit_actions;
mod event_feedback;
mod field_focus;
mod fields;
mod files;
mod focus;
mod gesture_clock;
mod gesture_steps;
mod grid;
mod handed;
mod header_actions;
mod help_key;
mod info;
mod inspector;
mod inspector_panel;
mod inspector_update;
mod main_detail;
mod map_mode;
mod menu_keys;
mod messages;
mod meter_bands;
mod meter_flow;
mod meter_kinds;
mod meter_popup;
mod meter_rows;
mod meter_score;
mod meter_setting;
mod meter_state;
mod mixer_band;
mod modulation_marks;
mod modulation_names;
#[cfg(test)]
mod name_field_tests;
#[cfg(test)]
mod number_box_tests;
mod output_band;
mod output_detail;
mod outputs;
mod overlay;
mod parameter_gesture;
mod path_band;
mod path_context;
mod performance;
mod quit;
mod remote;
mod scene_stop_feedback;
mod script_tab;
mod sections_menu;
mod selection;
mod settings_pane;
mod shortcuts;
mod sidebar;
mod source_name;
mod stage_settings;
mod state_capture;
mod status;
mod strip_rows;
mod style;
mod surface_reference;
#[cfg(test)]
mod test_level;
#[cfg(test)]
mod theme_pictures;
mod theme_setting;
mod throughput;
mod track_clipboard;
mod track_detail;
mod transport;
mod typing;
mod undo;
mod update;
mod view;
mod zoom;

fn main() -> iced::Result {
    let (initial_path, chrome) =
        chrome::startup(std::env::args_os().skip(1)).unwrap_or_else(|error| {
            eprintln!("{error}");
            std::process::exit(2);
        });
    let project = match &initial_path {
        Some(path) => qtable_engine::file::load(path).unwrap_or_else(|error| {
            eprintln!("could not open project: {error}");
            std::process::exit(2);
        }),
        None => capture::fixture_project().unwrap_or_else(files::new_project),
    };
    let initial_tempo = format_tempo(project.tempo.bpm());
    let engine = Engine::new(project).unwrap_or_else(|error| {
        eprintln!("could not start qtable engine: {error}");
        std::process::exit(2);
    });
    let engine = Arc::new(Mutex::new(Some(engine)));
    let zoom = remote::saved_zoom();
    iced::application(
        move || {
            handed::install();
            let mut app = App::new(
                // The boot closure runs once; no other thread can poison this mutex.
                engine
                    .lock()
                    .unwrap()
                    .take()
                    .expect("application boots once"),
                initial_tempo.clone(),
                initial_path.clone(),
            );
            app.chrome = chrome;
            app.presets
                .use_folder(qtable_engine::library::user_folder());
            if let Err(error) = app.remote.start() {
                app.status.show_error(error);
            }
            settings_pane::apply_meter(&app);
            zoom::start(&mut app);
            theme_setting::start(&mut app);
            let column = sidebar::remembered::start(&mut app, sidebar::remembered::location());
            let (app, task) = capture::apply(app);
            (app, iced::Task::batch([column, task]))
        },
        update,
        view,
    )
    .window(iced::window::Settings {
        // iced doesn't scale this one by the zoom, as it does the size below.
        min_size: Some(zoom.least_on_screen()),
        icon: window_icon(),
        platform_specific: platform_specific_window(),
        ..iced::window::Settings::default()
    })
    .window_size(zoom.opening(capture::window_size().unwrap_or(dividers::DEFAULT_WINDOW)))
    .scale_factor(|app: &App| app.remote.zoom().factor())
    .title(App::title)
    .exit_on_close_request(false)
    .subscription(subscription)
    .theme(|app: &App| style::live_theme(&app.theme))
    .style(|app: &App, live| style::window(&app.theme, live))
    .settings(iced::Settings {
        default_text_size: iced::Pixels(style::detail::TEXT_SIZE as f32),
        ..iced::Settings::default()
    })
    .run()
}

/// The window icon: 128 by 128 straight-alpha RGBA, built from `assets/icon/qtable-icon.svg` by
/// `assets/icon/build.sh`. X11 and Windows show it; macOS ignores it and takes the Dock and Cmd+Tab
/// icon from the app bundle (`tools/package-macos.sh` builds one) or, for the bare binary that
/// `./qtable.sh` runs, from `dock_icon::install`; Wayland takes it from the desktop file.
fn window_icon() -> Option<iced::window::Icon> {
    iced::window::icon::from_rgba(
        include_bytes!("../assets/window-icon.rgba").to_vec(),
        128,
        128,
    )
    .ok()
}

/// On Linux the application id names the window to the desktop, which matches it to
/// `assets/linux/qtable.desktop` (and so to its icon) under Wayland as well as X11.
#[cfg(target_os = "linux")]
fn platform_specific_window() -> iced::window::settings::PlatformSpecific {
    iced::window::settings::PlatformSpecific {
        application_id: "qtable".to_string(),
        ..Default::default()
    }
}

#[cfg(not(target_os = "linux"))]
fn platform_specific_window() -> iced::window::settings::PlatformSpecific {
    iced::window::settings::PlatformSpecific::default()
}

fn subscription(app: &App) -> Subscription<Message> {
    Subscription::batch([
        remote::subscription(&app.remote),
        browser::receivers::subscription(app),
        iced::time::every(tick_interval(app)).map(|_| Message::Tick),
        iced::window::close_requests()
            .map(|value| Message::Files(FileMessage::CloseRequested(value))),
        quit::requests(),
        handed::requests(),
        iced::event::listen_with(|event, status, _| window_event(event, status)),
        iced::keyboard::listen().map(|event| match event {
            iced::keyboard::Event::ModifiersChanged(modifiers)
            | iced::keyboard::Event::KeyPressed { modifiers, .. }
            | iced::keyboard::Event::KeyReleased { modifiers, .. } => {
                Message::ModifiersChanged(modifiers)
            }
        }),
    ])
}

/// Subscription-side shortcuts run only after the window's key gate and field widgets.
fn window_event(event: iced::Event, status: iced::event::Status) -> Option<Message> {
    match event {
        iced::Event::Mouse(iced::mouse::Event::ButtonPressed(_))
        | iced::Event::Touch(iced::touch::Event::FingerPressed { .. }) => {
            Some(Message::PointerPressed)
        }
        iced::Event::Mouse(iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left)) => {
            Some(Message::Browser(crate::browser::Action::Release))
        }
        iced::Event::Mouse(iced::mouse::Event::ButtonReleased(_))
        | iced::Event::Touch(iced::touch::Event::FingerLifted { .. }) => {
            Some(Message::CheckFieldFocus)
        }
        iced::Event::Window(iced::window::Event::Unfocused) => Some(Message::ReleaseKeys),
        iced::Event::Window(iced::window::Event::Focused) => {
            Some(Message::Presets(browser::presets::Action::Rescan))
        }
        iced::Event::Window(iced::window::Event::Resized(size)) => {
            Some(Message::WindowResized(size))
        }
        iced::Event::Window(iced::window::Event::Opened { size, .. }) => {
            Some(Message::WindowOpened(size))
        }
        iced::Event::Window(iced::window::Event::Rescaled(scale)) => {
            Some(Message::ScreenScale(scale))
        }
        iced::Event::Mouse(iced::mouse::Event::CursorMoved { position }) => {
            Some(Message::CursorMoved(position))
        }
        iced::Event::Mouse(iced::mouse::Event::CursorLeft) => Some(Message::PointerLeft),
        iced::Event::Keyboard(iced::keyboard::Event::KeyReleased { key, .. }) => {
            Some(Message::KeyReleased(key))
        }
        iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
            ref key,
            ref modified_key,
            modifiers,
            repeat,
            ..
        }) if status == iced::event::Status::Ignored
            && chrome::event_shortcut(key, modified_key, modifiers, repeat, status).is_some() =>
        {
            chrome::event_shortcut(key, modified_key, modifiers, repeat, status)
                .map(Message::ToggleRegion)
        }
        iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
            ref modified_key,
            modifiers,
            repeat,
            ..
        }) if clip_shortcuts::typed(
            modified_key,
            modifiers,
            repeat,
            status == iced::event::Status::Ignored,
        )
        .is_some() =>
        {
            Some(Message::ClipShortcut(clip_shortcuts::Shortcut::TypeMessage))
        }
        iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
            key,
            modifiers,
            repeat,
            ..
        }) => Some(Message::KeyPressed {
            key,
            modifiers,
            repeat,
            ignored: status == iced::event::Status::Ignored,
        }),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
