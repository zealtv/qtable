//! The left column's Monitor view: what the selection sends, as the Monitor device's Table or
//! Log, in one-line rows that gain columns as the column widens.
//!
//! It follows the selection (`following`): a track, several, a group, an Output, the devices
//! chosen in Device View, or everything with a scene, Main or nothing selected. Hold keeps it on
//! one thing, by identity, so a held group still follows its members. All of it belongs to the
//! GUI session: no edit, no undo step, nothing in the set or on disk. Pause and Clear touch
//! neither the engine's log nor a Monitor device.
//!
//! It holds the engine's send tap (`Engine::watch_sent`) only while it is on screen, so a closed
//! column costs the send path nothing.
use super::{ColumnView, msg as sidebar_msg};
use crate::app::App;
use crate::control::measure::{self, Face as Measured};
use crate::control::{Button, Face, SizeRole, Text as TextKind, Toggle, ViewTab, device_layout};
use crate::control_focus::{ControlOwner, View};
use crate::device_chain::monitor_face::{self as face, Column, Feed, Lines, Watch};
use crate::drafts::{Control, ControlId};
use crate::info::Id;
use crate::messages::Message;
use crate::source_name::Namer;
use crate::style::detail;
use iced::widget::{Space, column, container, responsive, row, scrollable, text};
use iced::{Element, Length, Size, Task};
use qtable_engine::model::{
    DeviceId, DeviceRole, MonitorDevice, MonitorView, Project, TrackId, TrackKind,
};
use qtable_engine::sent::{RING, SentMessage, SentScope, SentWatch};
use std::time::{Instant, SystemTime};

#[cfg(test)]
mod cost_tests;
#[cfg(test)]
pub(super) mod tests;

/// The log lines the view shows.
const LOG_LINES: usize = 500;
/// From one row's top to the next: a label row and the gap under it.
const PITCH: f32 = detail::DEVICE_LABEL_ROW + detail::DEVICE_ROW_GAP;
/// Rows built past the ones that fit, so a scroll shows no gap before the next frame.
const OVERSCAN: usize = 2;

/// What the view shows the messages of, by identity: its scope is worked out at each read, so a
/// group's members and an Output's senders stay current.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Followed {
    Everything,
    /// Track headers: one, or several selected together (a group among them stands for its
    /// members).
    Tracks(Vec<TrackId>),
    /// A group or an Output: what a Monitor on it sees.
    Strip(TrackId),
    /// Devices of one track: what they send, and not the clip's own messages.
    Devices {
        track: TrackId,
        devices: Vec<DeviceId>,
    },
    /// One processor, a Monitor or a device that acts on what passes: what left that reached it at its
    /// place in the chain.
    Through(DeviceId),
}

#[derive(Default)]
pub(crate) struct State {
    /// The view, the filter and Pause, in the shape the shared table and log read. Never stored.
    settings: MonitorDevice,
    held: Option<Followed>,
    watch: Watch,
    /// Keeps the engine's send tap on while the view is on screen.
    tap: Option<SentWatch>,
    /// What `watch` last read; None before the first read since the view came on screen.
    read_for: Option<Followed>,
    /// The view was hidden while paused, so its counts belong to a log the engine may have
    /// started over.
    stale: bool,
    /// How far the rows are scrolled.
    offset: f32,
    /// What the rows were of when another view took their place: the same comes back where it was.
    left: Option<Followed>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Action {
    View(MonitorView),
    /// The filter's text, as typed: it filters at once.
    Filter(String),
    /// Return in the filter: nothing is left to do.
    Submit,
    Pause,
    Clear,
    Hold,
    Scrolled(f32),
}

fn msg(action: Action) -> Message {
    sidebar_msg(super::Action::Monitor(action))
}

/// What the selection asks for. `by_device` lets the chain's selected devices narrow it.
fn following(app: &App, by_device: bool) -> Followed {
    let (project, selection) = (app.project(), &app.selection);
    if selection.scene.is_some() {
        return Followed::Everything;
    }
    let Some(track) = crate::device_chain::chain_track(app).and_then(|track| project.track(track))
    else {
        return Followed::Everything;
    };
    if by_device {
        let devices: Vec<_> = track
            .devices
            .iter()
            // A modulator sends nothing and nothing passes it, so one selected narrows nothing.
            .filter(|device| device.kind.capabilities().role != DeviceRole::Modulator)
            .filter(|device| selection.devices.contains(&device.id))
            .collect();
        match devices[..] {
            [] => {}
            [one] if one.kind.capabilities().role == DeviceRole::Processor => {
                return Followed::Through(one.id);
            }
            _ => {
                return Followed::Devices {
                    track: track.id,
                    devices: devices.iter().map(|device| device.id).collect(),
                };
            }
        }
    }
    let several = selection.clip.is_none()
        && selection.tracks.len() > 1
        && selection.tracks.contains(&track.id);
    match track.kind {
        TrackKind::Main => Followed::Everything,
        TrackKind::Track | TrackKind::Group if several => {
            Followed::Tracks(selection.tracks.clone())
        }
        TrackKind::Track => Followed::Tracks(vec![track.id]),
        TrackKind::Group | TrackKind::Output => Followed::Strip(track.id),
    }
}

/// The messages `followed` stands for now; None once what it names has gone from the project.
fn scope(project: &Project, followed: &Followed) -> Option<SentScope> {
    match followed {
        Followed::Everything => Some(SentScope::All),
        Followed::Tracks(ids) => {
            let mut tracks = Vec::new();
            for id in ids {
                let found = match project.monitor_scope(*id) {
                    Some(SentScope::Tracks(found)) => found,
                    _ => continue,
                };
                tracks.extend(
                    found
                        .into_iter()
                        .filter(|id| !tracks.contains(id))
                        .collect::<Vec<_>>(),
                );
            }
            let gone = ids.iter().all(|id| project.track(*id).is_none());
            (!gone).then_some(SentScope::Tracks(tracks))
        }
        Followed::Strip(id) => project.monitor_scope(*id),
        Followed::Devices { track, devices } => {
            let there = project.track(*track)?;
            let devices: Vec<_> = devices
                .iter()
                .copied()
                .filter(|id| there.device(*id).is_some())
                .collect();
            (!devices.is_empty()).then_some(SentScope::Devices {
                track: *track,
                devices,
            })
        }
        Followed::Through(id) => project.monitor_scope_of(*id),
    }
}

/// The scope line's words.
fn name(project: &Project, followed: &Followed) -> String {
    let track_name = |id: TrackId| {
        project
            .track(id)
            .map_or_else(|| crate::source_name::GONE.to_owned(), |t| t.name.clone())
    };
    let device_name = |id: DeviceId| {
        project.device(id).map_or_else(
            || crate::source_name::GONE.to_owned(),
            |(_, d)| d.name.clone(),
        )
    };
    let more = |count: usize| match count {
        0 | 1 => String::new(),
        count => format!(" + {} more", count - 1),
    };
    match followed {
        Followed::Everything => "Everything".to_owned(),
        Followed::Tracks(ids) => {
            // The first in the set's order, however they were clicked.
            let first = project
                .tracks
                .iter()
                .map(|t| t.id)
                .find(|id| ids.contains(id))
                .or(ids.first().copied());
            format!(
                "{}{}",
                first.map(track_name).unwrap_or_default(),
                more(ids.len())
            )
        }
        Followed::Strip(id) => match project.track(*id).map(|t| t.kind) {
            Some(TrackKind::Output) => format!("\u{2192} {}", track_name(*id)),
            _ => format!("{} (group)", track_name(*id)),
        },
        Followed::Devices { track, devices } => format!(
            "{} \u{203a} {}{}",
            track_name(*track),
            devices
                .first()
                .copied()
                .map(device_name)
                .unwrap_or_default(),
            more(devices.len())
        ),
        Followed::Through(id) => {
            let track = project.device(*id).map(|(track, _)| track.id);
            match track {
                Some(track) => format!("{} \u{203a} {}", track_name(track), device_name(*id)),
                None => crate::source_name::GONE.to_owned(),
            }
        }
    }
}

/// The strip whose Monitor would show the same: it decides whether a source's name leads with its
/// track and whether an Output column tells rows apart. None for several tracks.
fn strip_of(project: &Project, followed: &Followed) -> Option<TrackId> {
    match followed {
        Followed::Everything => Some(project.main.id),
        Followed::Tracks(ids) => match ids[..] {
            [one] => Some(one),
            _ => None,
        },
        Followed::Strip(id) => Some(*id),
        Followed::Devices { track, .. } => Some(*track),
        Followed::Through(id) => project.device(*id).map(|(track, _)| track.id),
    }
}

/// Whether rows need their Output named: as the Monitor device decides for one strip; for several
/// tracks, when they reach more than one Output between them.
fn shows_output(project: &Project, followed: &Followed) -> bool {
    match (strip_of(project, followed), followed) {
        (Some(strip), _) => face::shows_output(project, strip),
        (None, Followed::Tracks(_)) => {
            // By the tracks that send: a group's members may route elsewhere than it does.
            let Some(SentScope::Tracks(tracks)) = scope(project, followed) else {
                return false;
            };
            let mut outputs: Vec<_> = tracks
                .iter()
                .flat_map(|id| project.resolved_route(*id))
                .collect();
            outputs.sort_by_key(|id| id.0);
            outputs.dedup();
            outputs.len() > 1
        }
        (None, _) => false,
    }
}

impl State {
    fn paused(&self) -> bool {
        self.settings.paused
    }

    /// What the view shows now: frozen while paused, else the held thing, else the selection's.
    fn shown(&self, app: &App) -> Followed {
        if self.paused()
            && let Some(read) = &self.read_for
        {
            return read.clone();
        }
        self.held
            .clone()
            .unwrap_or_else(|| following(app, app.sidebar.by_device))
    }

    /// Another set: its tracks and devices are others, whatever their ids. The view and the
    /// filter stay, as the column does.
    pub(crate) fn reset_for_project(&mut self) {
        self.held = None;
        self.left = None;
        self.settings.paused = false;
        self.restart();
    }

    /// The log's messages as shown, newest first.
    fn log_shown(&self) -> Vec<&(SentMessage, SystemTime)> {
        let mut shown = face::admitted_log(&self.watch.feed, &self.settings, self.watch.cleared);
        shown.truncate(LOG_LINES);
        shown
    }

    /// With nothing to list the window holds no scrolling list, and the next one starts at its
    /// top.
    fn settle(&mut self) {
        if self.offset == 0.0 {
            return;
        }
        let empty = match self.settings.view {
            MonitorView::Table => {
                face::admitted(&self.watch.feed, &self.settings, &self.watch.baseline)
                    .0
                    .is_empty()
            }
            MonitorView::Log => self.log_shown().is_empty(),
        };
        if empty {
            self.offset = 0.0;
        }
    }

    /// Start over: the next read counts from what the engine has then.
    fn restart(&mut self) {
        self.watch = Watch::default();
        self.read_for = None;
        self.stale = false;
    }
}

/// After every message: hold the tap while the view shows and let go of it after, release a Hold
/// whose thing has gone, and read at once when what it follows changed.
pub(crate) fn follow(app: &mut App) -> Task<Message> {
    if !super::shows(app, ColumnView::Monitor) {
        let state = &mut app.sidebar.monitor;
        if state.tap.take().is_some() {
            state.left = state.read_for.clone();
            if state.paused() {
                state.stale = true;
            } else {
                state.restart();
            }
        }
        return Task::none();
    }
    if let Some(held) = &app.sidebar.monitor.held
        && scope(app.project(), held).is_none()
    {
        app.sidebar.monitor.held = None;
    }
    if app.sidebar.monitor.tap.is_none() {
        app.sidebar.monitor.tap = Some(app.engine.watch_sent());
        let state = &mut app.sidebar.monitor;
        if state.paused() && state.left.take().is_some() {
            return super::scroll_to(rows_id(), state.offset);
        }
    }
    let state = &app.sidebar.monitor;
    if state.paused() || state.read_for.as_ref() == Some(&state.shown(app)) {
        return Task::none();
    }
    read(app, false)
}

/// On the GUI's tick.
pub(crate) fn poll(app: &mut App) -> Task<Message> {
    let state = &app.sidebar.monitor;
    if state.tap.is_some() && !state.paused() {
        return read(app, false);
    }
    Task::none()
}

/// Read what the view shows now: the log where it shows, or the engine's whole log, whatever the
/// filter, to `freeze`. Whoever asks, the first read of a new subject lets go of the last one's
/// Clear and counts, and returns a scroll to the top: a tick may see the change before `follow`.
fn read(app: &mut App, freeze: bool) -> Task<Message> {
    let shown = app.sidebar.monitor.shown(app);
    let Some(scope) = scope(app.project(), &shown) else {
        return Task::none();
    };
    let new = app.sidebar.monitor.read_for.as_ref() != Some(&shown);
    if new {
        let watch = &mut app.sidebar.monitor.watch;
        watch.cleared = None;
        watch.baseline.clear();
        watch.feed = Feed::empty();
    }
    let state = &app.sidebar.monitor;
    let now = Instant::now();
    // Unfiltered, so an empty table can say whether the filter emptied it.
    let rows = app.engine.sent_table(&scope, now);
    let messages = if freeze {
        app.engine.sent_recent(&scope, RING)
    } else if state.settings.view == MonitorView::Log {
        app.engine
            .sent_recent_matching(&scope, LOG_LINES, |address| state.settings.admits(address))
    } else {
        Vec::new()
    };
    let feed = Feed::gathered(app, now, rows, messages, &state.watch.feed);
    let state = &mut app.sidebar.monitor;
    if state.read_for.is_none() {
        // Drops before the view opened are not its own.
        state.watch.drops_from = feed.dropped;
    }
    state.watch.feed = feed;
    state.read_for = Some(shown);
    state.settle();
    if new {
        let left = state.left.take();
        if left.is_some() && left == state.read_for {
            return super::scroll_to(rows_id(), state.offset);
        }
        return to_top(app);
    }
    Task::none()
}

fn to_top(app: &mut App) -> Task<Message> {
    app.sidebar.monitor.offset = 0.0;
    super::scroll_to(rows_id(), 0.0)
}

pub(super) fn rows_id() -> iced::widget::Id {
    iced::widget::Id::new("sidebar-monitor-rows")
}

pub(crate) fn update(app: &mut App, action: Action) -> Task<Message> {
    match action {
        Action::View(view) => {
            if app.sidebar.monitor.settings.view == view {
                return Task::none();
            }
            app.sidebar.monitor.settings.view = view;
            return Task::batch([read_unless_paused(app), to_top(app)]);
        }
        Action::Filter(filter) => {
            app.sidebar.monitor.settings.filter = filter;
            let read = read_unless_paused(app);
            app.sidebar.monitor.settle();
            return read;
        }
        Action::Submit => {}
        Action::Pause => {
            if app.sidebar.monitor.paused() {
                app.sidebar.monitor.settings.paused = false;
                if app.sidebar.monitor.stale {
                    app.sidebar.monitor.restart();
                }
                return read(app, false);
            }
            // Freeze both views as they are now, as the device does, with what the filter hides,
            // so that it still filters.
            let read = read(app, true);
            app.sidebar.monitor.settings.paused = true;
            return read;
        }
        Action::Clear => {
            app.sidebar.monitor.watch.clear();
            app.sidebar.monitor.settle();
        }
        Action::Hold => {
            let state = &app.sidebar.monitor;
            let held = match state.held {
                Some(_) => None,
                None => Some(state.shown(app)),
            };
            app.sidebar.monitor.held = held;
        }
        Action::Scrolled(offset) => app.sidebar.monitor.offset = offset,
    }
    Task::none()
}

fn read_unless_paused(app: &mut App) -> Task<Message> {
    if app.sidebar.monitor.paused() {
        return Task::none();
    }
    read(app, false)
}

/// Capture-only: the view open on its table or its log, filtered as asked.
#[cfg(any(test, feature = "dev-hooks"))]
pub(crate) fn capture(app: &mut App, log: bool) {
    let settings = &mut app.sidebar.monitor.settings;
    if log {
        settings.view = MonitorView::Log;
    }
    if let Ok(filter) = std::env::var("QTABLE_CAPTURE_SIDEBAR_FILTER") {
        settings.filter = filter;
    }
    super::show(app, ColumnView::Monitor);
}

/// The view with a line that has just changed, one that did half the fade ago and one at rest, for a picture.
#[cfg(test)]
pub(crate) fn just_changed(app: &mut App) {
    capture(app, false);
    let now = Instant::now();
    let output = app.project().outputs[0].id;
    let fade = qtable_engine::activity::FADE_WINDOW;
    let rows = [
        ("/lamp/now", now),
        ("/lamp/fading", now - fade / 2),
        ("/lamp/rest", now - fade),
    ];
    let rows = rows.map(|(address, last_seen)| qtable_engine::sent::AddressRow {
        output,
        address: address.into(),
        last_args: vec![qtable_engine::sent::OscType::Float(0.72)],
        count: 24,
        rate: 8.0,
        last_seen,
        source: qtable_engine::source::Source::Output(output),
    });
    app.sidebar.monitor.watch.feed = Feed {
        at: now,
        rows: rows.into(),
        ..Feed::empty()
    };
}

/// The columns that fit `width`, in their order, with their widths. Whole columns join as the
/// width grows; the address takes what is left. `output` says whether rows need their Output.
fn columns(width: f32, view: MonitorView, output: bool) -> Vec<(Column, Length)> {
    let arguments = (width / 3.0)
        .clamp(detail::SENT_ARGS_MIN_WIDTH, detail::MONITOR_ARGS_WIDTH)
        .round();
    let joins = |column: Column| match column {
        Column::Address | Column::Arguments => true,
        Column::Output => output && width >= detail::SENT_OUTPUT_FROM,
        Column::Time => width >= detail::SENT_TIME_FROM,
        Column::Count => width >= detail::SENT_COUNT_FROM,
        Column::Rate => width >= detail::SENT_RATE_FROM,
        Column::Source => width >= detail::SENT_SOURCE_FROM,
        Column::Age => width >= detail::SENT_AGE_FROM,
    };
    face::columns_of(view, true)
        .into_iter()
        .filter(|column| joins(*column))
        .map(|column| {
            let width = match column {
                Column::Arguments => Length::Fixed(arguments),
                Column::Output if width < detail::SENT_COUNT_FROM => {
                    Length::Fixed(detail::SENT_OUTPUT_MIN_WIDTH)
                }
                column => column.width(),
            };
            (column, width)
        })
        .collect()
}

/// The room the address has among `columns` in rows `width` wide.
fn address_room(width: f32, columns: &[(Column, Length)]) -> f32 {
    let fixed: f32 = columns
        .iter()
        .map(|(_, width)| match width {
            Length::Fixed(width) => *width,
            _ => 0.0,
        })
        .sum();
    let gaps = detail::CONTROL_GAP * columns.len().saturating_sub(1) as f32;
    (width - detail::DEVICE_SCROLL_GUTTER - fixed - gaps).max(0.0)
}

/// Which of `count` rows to build when scrolled by `offset` in `height`.
fn window(count: usize, offset: f32, height: f32) -> std::ops::Range<usize> {
    let fit = (height.max(0.0) / PITCH).ceil() as usize + OVERSCAN;
    let first = ((offset.max(0.0) / PITCH) as usize).min(count.saturating_sub(fit));
    first..(first + fit).min(count)
}

/// The view under the column's header.
pub(super) fn view(app: &App) -> Element<'_, Message> {
    responsive(move |size| body(app, size)).into()
}

fn body(app: &App, size: Size) -> Element<'_, Message> {
    let state = &app.sidebar.monitor;
    let project = app.project();
    let shown = state.shown(app);
    let feed = &state.watch.feed;
    let inner = size.width - 2.0 * detail::CONTROL_GAP;
    let columns = columns(inner, state.settings.view, shows_output(project, &shown));
    let lines = Lines {
        app,
        address_room: Some(address_room(inner, &columns)),
        columns,
        on: true,
        names: Namer::for_strip(
            project,
            strip_of(project, &shown).unwrap_or(project.main.id),
        ),
    };
    let (rows, rate) = face::admitted(feed, &state.settings, &state.watch.baseline);
    let (count, built): (usize, Vec<Element<'_, Message>>);
    let range;
    match state.settings.view {
        MonitorView::Table => {
            range = window(rows.len(), state.offset, size.height);
            count = rows.len();
            built = rows[range.clone()]
                .iter()
                .map(|(row, count)| {
                    let line = face::table_row(feed, row, *count, state.paused());
                    let about = vec![
                        line.address.clone(),
                        line.args.clone(),
                        route(&lines, line.source, line.output),
                        format!("{} messages, {} msg/s", line.count, line.rate),
                    ];
                    pitched(about, lines.table_line(line))
                })
                .collect();
        }
        MonitorView::Log => {
            let messages = state.log_shown();
            let offset = face::local_offset(SystemTime::now());
            range = window(messages.len(), state.offset, size.height);
            count = messages.len();
            built = messages[range.clone()]
                .iter()
                .map(|(sent, wall)| {
                    let line = face::log_line(sent, *wall, offset);
                    let about = vec![
                        line.address.clone(),
                        line.args.clone(),
                        route(&lines, line.source, line.output),
                        format!("Sent {}", line.time),
                    ];
                    pitched(about, lines.log_line(line))
                })
                .collect();
        }
    }
    let list: Element<'_, Message> = if count == 0 {
        let dim = |words: String| {
            let words = text(words).size(detail::TEXT_SIZE);
            container(words.color(app.theme.label_ink))
                .height(Length::Fill)
                .clip(true)
        };
        // Whether the filter alone hides what was sent.
        let unfiltered = MonitorDevice {
            filter: String::new(),
            ..state.settings.clone()
        };
        if face::admitted(feed, &unfiltered, &state.watch.baseline)
            .0
            .is_empty()
            || state.settings.filter.is_empty()
        {
            dim("Nothing sent yet".to_owned()).into()
        } else {
            dim(format!("No address contains \"{}\"", state.settings.filter)).into()
        }
    } else {
        let above = range.start as f32 * PITCH;
        let below = (count - range.end) as f32 * PITCH;
        crate::control::viewport::scrolled(
            app.theme.pixels,
            column![Space::new().height(above)]
                .extend(built)
                .push(Space::new().height(below))
                .padding(iced::Padding {
                    right: detail::DEVICE_SCROLL_GUTTER,
                    ..Default::default()
                }),
            |shown| {
                scrollable(shown)
                    .id(rows_id())
                    .direction(scrollable::Direction::Vertical(detail::scrollbar()))
                    .on_scroll(|viewport| msg(Action::Scrolled(viewport.absolute_offset().y)))
                    .width(Length::Fill)
                    .height(Length::Fill)
            },
        )
    };
    column![
        scope_line(app, &shown, inner),
        controls(
            app,
            inner,
            rate,
            face::dropped(feed, state.watch.drops_from)
        ),
        // The rows leave room for their scrollbar, and the headings stand over the rows.
        container(lines.head()).padding(iced::Padding {
            right: detail::DEVICE_SCROLL_GUTTER,
            ..Default::default()
        }),
        list,
    ]
    .spacing(detail::DEVICE_ROW_GAP)
    .padding([0.0, detail::CONTROL_GAP])
    .height(Length::Fill)
    .into()
}

/// "From clip 3 to bopOS".
fn route(lines: &Lines<'_>, source: qtable_engine::source::Source, output: TrackId) -> String {
    let output = face::output_name(lines.app.project(), output);
    let source = lines.names.name(source);
    if output.is_empty() {
        format!("From {source}")
    } else {
        format!("From {source} to {output}")
    }
}

/// One row at the list's pitch, which tells the Info View the whole message, since a narrow
/// column cuts the row and leaves columns out.
fn pitched(about: Vec<String>, line: Element<'_, Message>) -> Element<'_, Message> {
    let line = container(line)
        .height(PITCH)
        .align_y(iced::alignment::Vertical::Top);
    crate::info::region_about(
        line,
        move |_, _| Some((Id::SentRow, Some(crate::info::Subject::Sent(about.clone())))),
        Message::Info,
    )
}

fn id(name: &'static str) -> ControlId {
    ControlId::action(View::Browser, name, ControlOwner::Song)
}

fn sized(width: f32) -> SizeRole {
    SizeRole::Fixed {
        width,
        height: detail::MONITOR_CONTROL_HEIGHT,
    }
}

/// What the view shows, and Hold.
fn scope_line<'a>(app: &'a App, shown: &Followed, width: f32) -> Element<'a, Message> {
    let room = width - detail::SENT_HOLD_WIDTH - detail::CONTROL_GAP;
    let words = measure::fit_ellipsis(
        &name(app.project(), shown),
        room,
        Measured::canvas(detail::TEXT_SIZE as f32),
    );
    row![
        crate::info::help(
            container(device_layout::title_text(app.theme, words, true)).width(Length::Fill),
            Id::SentScope
        ),
        app.controls().toggle(
            Control::new(
                id("sent-hold"),
                Id::SentHold,
                Toggle {
                    label: "Hold".into(),
                },
            )
            .role(sized(detail::SENT_HOLD_WIDTH))
            .lit(app.sidebar.monitor.held.is_some()),
            msg(Action::Hold),
        ),
    ]
    .spacing(detail::CONTROL_GAP)
    .align_y(iced::Alignment::Center)
    .into()
}

/// Table and Log, the filter, Pause, Clear, the rate and the drops: on one line where they fit,
/// else the filter's line and a second that wraps.
fn controls(app: &App, width: f32, rate: f32, dropped: Option<u64>) -> Element<'_, Message> {
    let state = &app.sidebar.monitor;
    let controls = app.controls();
    let tab = |name, label: &'static str, width, view| {
        (
            Control::new(
                id(name),
                Id::SentView,
                ViewTab {
                    label: label.into(),
                },
            )
            .role(sized(width))
            .lit(state.settings.view == view),
            msg(Action::View(view)),
        )
    };
    let choose = row![
        controls.view_tabs([
            tab(
                "sent-table",
                "Table",
                detail::MONITOR_TABLE_WIDTH,
                MonitorView::Table
            ),
            tab(
                "sent-log",
                "Log",
                detail::MONITOR_LOG_WIDTH,
                MonitorView::Log
            ),
        ]),
        container(
            controls.text(
                Control::new(
                    id("sent-filter"),
                    Id::SentFilter,
                    TextKind {
                        placeholder: "Filter".into(),
                    },
                )
                .role(SizeRole::Row {
                    height: detail::MONITOR_CONTROL_HEIGHT,
                }),
                &state.settings.filter,
                |text| msg(Action::Filter(text)),
                msg(Action::Submit),
            )
        )
        .width(Length::Fill),
    ]
    .spacing(detail::CONTROL_GAP)
    .align_y(iced::Alignment::Center);
    let mut act = row![
        controls.toggle(
            Control::new(
                id("sent-pause"),
                Id::SentPause,
                Toggle {
                    label: "Pause".into(),
                },
            )
            .role(sized(detail::MONITOR_PAUSE_WIDTH))
            .lit(state.paused()),
            msg(Action::Pause),
        ),
        controls.button(
            Control::new(
                id("sent-clear"),
                Id::SentClear,
                Button {
                    face: Face::Text("Clear".into()),
                    latched: false,
                },
            )
            .role(sized(detail::MONITOR_CLEAR_WIDTH)),
            msg(Action::Clear),
        ),
        device_layout::title_text(app.theme, face::rate_text(rate), true),
    ]
    .spacing(detail::CONTROL_GAP)
    .align_y(iced::Alignment::Center);
    if let Some(count) = dropped {
        act = act.push(device_layout::title_text(
            app.theme,
            format!("{count} dropped"),
            true,
        ));
    }
    if width >= detail::SENT_ONE_LINE_FROM {
        row![choose.width(Length::Fill), act]
            .spacing(detail::CONTROL_GAP)
            .into()
    } else {
        column![choose, act.wrap()]
            .spacing(detail::DEVICE_ROW_GAP)
            .into()
    }
}
