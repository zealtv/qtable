//! A Monitor message held independently of the live feed. Both views capture the message
//! drawn under the pointer, before another tick can replace or reorder the feed.
use super::{Action, clock_text, local_offset, msg};
use crate::app::App;
use crate::control::measure::{self, Face};
use crate::control::menu::{self, Anchor};
use crate::messages::Message;
use crate::overlay::Overlay;
use crate::style::detail;
use iced::widget::{column, responsive, scrollable};
use iced::{Element, Length, Point, Size, Task};
use qtable_engine::sent::OscType;
use std::time::Instant;

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Snapshot {
    pub at: Instant,
    pub address: String,
    pub args: Vec<OscType>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Open {
    pub at: Point,
    pub snapshot: Snapshot,
    pub time: String,
}

pub(super) fn open(app: &mut App, snapshot: Snapshot) {
    let wall = app.engine.sent_wall_time(snapshot.at);
    app.open_overlay(Overlay::MonitorMessage(Open {
        at: app.cursor,
        snapshot,
        time: clock_text(wall, local_offset(wall)),
    }));
}

pub(super) fn copy(app: &App) -> Task<Message> {
    match &app.overlay {
        Some(Overlay::MonitorMessage(open)) => iced::clipboard::write(contents(open)),
        _ => Task::none(),
    }
}

/// Lossless values with explicit OSC types, including nested array elements and blob bytes.
fn argument(arg: &OscType) -> String {
    match arg {
        OscType::Int(v) => format!("Int {v}"),
        OscType::Float(v) => format!("Float {v}"),
        OscType::String(v) => format!("String {v:?}"),
        OscType::Blob(bytes) => format!(
            "Blob 0x{}",
            bytes.iter().map(|b| format!("{b:02X}")).collect::<String>()
        ),
        OscType::Time(v) => format!("Time seconds={} fractional={}", v.seconds, v.fractional),
        OscType::Long(v) => format!("Long {v}"),
        OscType::Double(v) => format!("Double {v}"),
        OscType::Char(v) => format!("Char {v:?}"),
        OscType::Color(v) => format!("Color {v}"),
        OscType::Midi(v) => format!("Midi {v}"),
        OscType::Bool(v) => format!("Bool {v}"),
        OscType::Array(v) => format!(
            "Array [{}]",
            v.content
                .iter()
                .map(argument)
                .collect::<Vec<_>>()
                .join(", ")
        ),
        OscType::Nil => "Nil".into(),
        OscType::Inf => "Inf".into(),
    }
}

fn arguments(snapshot: &Snapshot) -> String {
    snapshot
        .args
        .iter()
        .enumerate()
        .map(|(i, value)| format!("{}  {}", i + 1, argument(value)))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Exactly the text in the inspector, for Copy and for formatting tests.
fn contents(open: &Open) -> String {
    format!(
        "{}\nTime {}\n{} arguments\n{}",
        open.snapshot.address,
        open.time,
        open.snapshot.args.len(),
        arguments(&open.snapshot)
    )
}

/// Fit the full text and header, with the shared menu insets and scrollbar room. Oversized
/// strings wrap at the maximum width; the body still scrolls vertically.
fn panel_size(pixels: crate::control::pixels::Pixels, open: &Open, window: Size) -> Size {
    let face = Face::canvas(detail::TEXT_SIZE as f32);
    let content = contents(open);
    let longest = content
        .lines()
        .chain(["Monitor message", "Copy message"])
        .map(|line| measure::width(line, face))
        .fold(0.0, f32::max)
        .ceil();
    let insets = detail::MESSAGE_POPUP_MAX_WIDTH - menu::row_room(detail::MESSAGE_POPUP_MAX_WIDTH);
    let width = (longest + insets + detail::SCROLLBAR_GUTTER)
        .min(detail::MESSAGE_POPUP_MAX_WIDTH)
        .min(window.width);
    let fixed = menu::content_height(2, 1);
    let body = menu::content_height(detail::MESSAGE_POPUP_ROWS, 0)
        .min((window.height - menu::panel_height(pixels, fixed)).max(0.0));
    Size::new(width, menu::panel_height(pixels, fixed + body))
}

pub(crate) fn view<'a>(app: &App, open: Open) -> Element<'a, Message> {
    let theme = app.theme;
    let highlighted = crate::menu_keys::highlighted(app, 0, false);
    responsive(move |window| {
        let size = panel_size(theme.pixels, &open, window);
        let body = size.height - menu::panel_height(theme.pixels, menu::content_height(2, 1));
        let open = open.clone();
        menu::layer(Anchor::point(open.at), Message::CloseOverlay, move || {
            let copy = menu::item(
                &theme,
                menu::Item::new("Copy message", ())
                    .highlighted(highlighted)
                    .on_press_maybe(Some(msg(Action::CopyInspection))),
                |view, ()| view,
            );
            let text = menu::paragraph(&theme, contents(&open));
            let panel = menu::panel(
                column![
                    menu::heading(&theme, "Monitor message"),
                    copy,
                    menu::separator(&theme),
                    crate::control::viewport::scrolled(theme.pixels, text, |shown| {
                        scrollable(shown)
                            .direction(scrollable::Direction::Vertical(detail::scrollbar()))
                            .height(Length::Fixed(body))
                    }),
                ],
                size.width,
                &theme,
            );
            (panel.into(), size)
        })
    })
    .into()
}

#[cfg(test)]
mod tests;

/// A compact frame capture: 64 points with x, y and size (192 values plus the count).
#[cfg(any(test, feature = "dev-hooks"))]
pub(crate) fn prepare_capture(app: &mut App, device: qtable_engine::model::DeviceId) {
    use qtable_engine::model::{ParticleForm, PointField, TemplateArgument};
    if std::env::var_os("QTABLE_CAPTURE_MONITOR_INSPECT").is_none() {
        return;
    }
    let Some(mut settings) = app
        .project()
        .device(device)
        .and_then(|(_, d)| d.particles())
        .map(|p| p.settings.clone())
    else {
        return;
    };
    settings.form = ParticleForm::Frame;
    settings.update.arguments = [PointField::X, PointField::Y, PointField::Size]
        .into_iter()
        .map(TemplateArgument::point)
        .collect();
    crate::edit_actions::run_edit(
        app,
        qtable_engine::engine::Command::Edit(qtable_engine::edit::ProjectEdit::SetParticles {
            device,
            settings,
        }),
    );
}

/// Capture a real 64-point stream message through the same action as the right click.
#[cfg(any(test, feature = "dev-hooks"))]
pub(crate) fn capture(app: &App) -> Task<Message> {
    if std::env::var_os("QTABLE_CAPTURE_MONITOR_INSPECT").is_none() || app.tick_count != 31 {
        return Task::none();
    }
    let snapshot = super::shown_monitors(app)
        .into_iter()
        .find_map(|(id, _, _)| {
            let row = app
                .monitors
                .get(id)?
                .feed
                .rows
                .iter()
                .find(|row| row.last_args.len() == 193)?;
            Some((
                id,
                Snapshot {
                    at: row.last_seen,
                    address: row.address.clone(),
                    args: row.last_args.clone(),
                },
            ))
        });
    let Some((id, snapshot)) = snapshot else {
        return Task::none();
    };
    crate::control_focus::bounds(capture_id(id)).then(move |bounds| {
        let Some(bounds) = bounds else {
            return Task::none();
        };
        let at = Point::new(bounds.x + detail::CONTROL_GAP, bounds.center_y());
        Task::done(Message::CursorMoved(at))
            .chain(Task::done(msg(Action::Inspect(snapshot.clone()))))
    })
}

#[cfg(any(test, feature = "dev-hooks"))]
fn capture_id(device: qtable_engine::model::DeviceId) -> crate::drafts::ControlId {
    crate::drafts::ControlId::action(
        crate::control_focus::View::Track,
        "monitor-capture-message",
        crate::control_focus::ControlOwner::Device(device),
    )
}

/// Tag only the capture's frame row, so the capture click is located from the rendered,
/// scroll-clipped line instead of a guessed window coordinate.
#[cfg(any(test, feature = "dev-hooks"))]
pub(super) fn capture_row<'a>(
    app: &App,
    device: qtable_engine::model::DeviceId,
    frame: bool,
    row: Element<'a, Message>,
) -> Element<'a, Message> {
    if frame && std::env::var_os("QTABLE_CAPTURE_MONITOR_INSPECT").is_some() {
        app.control_focus.outlines(app.theme).wrap(
            capture_id(device),
            false,
            false,
            row,
            Message::ControlFocused,
        )
    } else {
        row
    }
}
