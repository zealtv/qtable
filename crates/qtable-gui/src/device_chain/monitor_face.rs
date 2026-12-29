//! The Monitor's face (the accepted design of 2026-11-30, "Its face"): what reaches it at its place
//! in the chain, as a table with one row per address or as a log, newest first. Its title strip holds the
//! Table/Log switch, the address filter, Pause and Clear, and a dropped-count readout once
//! copies were dropped; collapsed, it shows only the message rate.
//!
//! The face reads the engine only through `Engine::monitor_table`, `monitor_recent` and
//! `sent_dropped`, on the GUI's tick, so where a Monitor's messages come from can change
//! behind them. The view, the filter and Pause are stored settings and change through
//! `ProjectEdit::SetMonitor` (so ⌘Z undoes a Pause); the filter is a draft while it is typed (the
//! face filters by it at once) and lands as one edit on Enter, when focus leaves the field or
//! after a short pause. Pause freezes this view's feed. Clear is runtime state of this window: it
//! hides what was sent before it and counts from there, in this view only. Neither touches the
//! engine's shared log or another Monitor.
use super::{Action as ChainAction, shown_track};
use crate::app::App;
use crate::control::device_layout;
use crate::control::{Button, Face, SizeRole, Text as TextKind, Toggle, ViewTab, theme};
use crate::control_focus::{ControlOwner, View};
use crate::drafts::{Control, ControlId, DraftKey};
use crate::info::Id;
use crate::messages::Message;
use crate::style::detail;
use iced::widget::{Space, column, container, mouse_area, row, scrollable, text};
use iced::{Color, Element, Length, Task};
use qtable_engine::activity::FADE_WINDOW;
use qtable_engine::edit::ProjectEdit;
use qtable_engine::engine::Command;
use qtable_engine::model::{
    Device, DeviceId, DeviceKind, MonitorDevice, MonitorView, Project, TrackId, TrackKind,
};
use qtable_engine::sent::{AddressRow, OscType, SentMessage};
use qtable_engine::source::Source;
use std::collections::HashMap;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

pub(crate) mod inspection;

/// The newest messages the log reads, and so shows.
const LOG_LINES: usize = 200;

/// How long after the last keystroke the filter's draft lands as an edit.
const FILTER_PAUSE: std::time::Duration = std::time::Duration::from_millis(400);

pub(crate) fn width(device: &Device) -> f32 {
    if device.expanded {
        detail::MONITOR_WIDTH
    } else {
        detail::MONITOR_COLLAPSED_WIDTH
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Action {
    /// A copy of the message drawn under the right click, independent of later polls.
    Inspect(inspection::Snapshot),
    CopyInspection,
    View(DeviceId, MonitorView),
    /// The filter's new text, as typed: a draft, not yet an edit.
    Filter(DeviceId, String),
    Pause(DeviceId),
    Clear(DeviceId),
    /// Return in the filter field: lands the draft.
    Submit(DeviceId),
}

/// Row counts at a Clear, by output and address.
pub(crate) type Baseline = HashMap<(TrackId, String), u64>;

/// What a Monitor last read.
pub(crate) struct Feed {
    /// When it was read.
    pub(crate) at: Instant,
    pub(crate) rows: Vec<AddressRow>,
    /// Newest first, each with the wall-clock time it left.
    pub(crate) log: Vec<(SentMessage, SystemTime)>,
    /// The engine's drop count when it was read.
    pub(crate) dropped: u64,
    /// When each row's arguments last differed from the read before, by output and address.
    /// A row missing here counts from its last message. The accent follows this, so a row that
    /// keeps resending one value does not stay lit.
    pub(crate) changed: HashMap<(TrackId, String), Instant>,
}

impl Feed {
    pub(crate) fn empty() -> Self {
        Self {
            at: Instant::now(),
            rows: Vec::new(),
            log: Vec::new(),
            dropped: 0,
            changed: HashMap::new(),
        }
    }

    /// What was read at `now`: the table's rows and the log's messages, newest first, given the
    /// read `before` it.
    pub(crate) fn gathered(
        app: &App,
        now: Instant,
        rows: Vec<AddressRow>,
        messages: Vec<SentMessage>,
        before: &Feed,
    ) -> Self {
        // One clock read serves every line.
        let wall = app.engine.sent_wall_time(now);
        let log = messages
            .into_iter()
            .map(|sent| {
                let ago = now.saturating_duration_since(sent.at);
                let since = sent.at.saturating_duration_since(now);
                (sent, wall - ago + since)
            })
            .collect();
        Self {
            at: now,
            changed: changed_since(Some(before), &rows),
            rows,
            log,
            dropped: app.engine.sent_dropped(),
        }
    }
}

/// When each of `rows` last changed its arguments, given the read before: a new row, or one
/// whose arguments differ, changed with its last message; one that kept its arguments keeps its
/// earlier time.
fn changed_since(
    before: Option<&Feed>,
    rows: &[AddressRow],
) -> HashMap<(TrackId, String), Instant> {
    let earlier: HashMap<(TrackId, &str), &AddressRow> = before
        .map(|feed| {
            feed.rows
                .iter()
                .map(|row| ((row.output, row.address.as_str()), row))
                .collect()
        })
        .unwrap_or_default();
    rows.iter()
        .map(|row| {
            let at = match (earlier.get(&(row.output, row.address.as_str())), before) {
                (Some(old), Some(feed)) if old.last_args == row.last_args => feed
                    .changed
                    .get(&(row.output, row.address.clone()))
                    .copied()
                    .unwrap_or(old.last_seen),
                _ => row.last_seen,
            };
            ((row.output, row.address.clone()), at)
        })
        .collect()
}

/// One Monitor's runtime state in this window.
pub(crate) struct Watch {
    pub(crate) feed: Feed,
    /// Log lines sent at or before this are hidden.
    pub(crate) cleared: Option<Instant>,
    /// Each row's count when this view was last cleared: the table shows what counted since,
    /// and hides a row that has not sent again.
    pub(crate) baseline: Baseline,
    /// The drop count when this view was last cleared (or first opened).
    pub(crate) drops_from: u64,
    /// When the filter draft last changed, until it lands.
    pub(crate) typed: Option<Instant>,
}

impl Default for Watch {
    fn default() -> Self {
        Self {
            feed: Feed::empty(),
            cleared: None,
            baseline: Baseline::new(),
            drops_from: 0,
            typed: None,
        }
    }
}

impl Watch {
    /// Hide what was shown so far, and count from here.
    pub(crate) fn clear(&mut self) {
        self.cleared = Some(Instant::now());
        self.baseline = self
            .feed
            .rows
            .iter()
            .map(|row| ((row.output, row.address.clone()), row.count))
            .collect();
        self.drops_from = self.feed.dropped;
    }
}

/// The Monitors this window has shown, by device.
#[derive(Default)]
pub(crate) struct Views(HashMap<DeviceId, Watch>);

impl Views {
    pub(crate) fn get(&self, device: DeviceId) -> Option<&Watch> {
        self.0.get(&device)
    }

    pub(crate) fn entry(&mut self, device: DeviceId) -> &mut Watch {
        self.0.entry(device).or_default()
    }
}

/// The Monitors on the shown track: their ids, settings and whether they are expanded.
fn shown_monitors(app: &App) -> Vec<(DeviceId, MonitorDevice, bool)> {
    let Some(track) = shown_track(app).and_then(|id| app.project().track(id)) else {
        return Vec::new();
    };
    track
        .devices
        .iter()
        .filter_map(|device| match &device.kind {
            DeviceKind::Monitor(settings) => Some((device.id, settings.clone(), device.expanded)),
            _ => None,
        })
        .collect()
}

/// On the GUI's tick: read what each Monitor on the shown track shows, unless it is paused or
/// off (Device On): an off Monitor keeps its last view, dimmed, and the engine records nothing
/// for it. Forgets the runtime state of Monitors that no longer exist.
pub(crate) fn poll(app: &mut App) {
    let monitors = shown_monitors(app);
    if app.monitors.0.len() > monitors.len() {
        let gone: Vec<_> = app
            .monitors
            .0
            .keys()
            .filter(|id| app.project().device(**id).is_none())
            .copied()
            .collect();
        for id in gone {
            app.monitors.0.remove(&id);
        }
    }
    for (id, settings, expanded) in monitors {
        read(app, id, expanded && settings.view == MonitorView::Log);
    }
    // A short pause after the last keystroke lands the filter, as Enter would.
    if let Some(id) = app.pending_field.and_then(|field| match field {
        DraftKey::Monitor(id) => Some(id),
        _ => None,
    }) && app
        .monitors
        .get(id)
        .and_then(|watch| watch.typed)
        .is_some_and(|at| at.elapsed() >= FILTER_PAUSE)
    {
        crate::typing::commit(app, &[crate::typing::Draft::Field]);
    }
}

/// Read one Monitor's feed now, if its view isn't paused and Device On is on. `log` also reads
/// its newest messages.
fn read(app: &mut App, device: DeviceId, log: bool) {
    if paused(app, device) {
        return;
    }
    fetch(app, device, log);
}

/// Whether the Monitor `device` is paused: a stored setting, so an undo or a reload carries it.
fn paused(app: &App, device: DeviceId) -> bool {
    matches!(
        app.project().device(device),
        Some((_, Device { kind: DeviceKind::Monitor(settings), .. })) if settings.paused
    )
}

/// Read one Monitor's feed now, whether or not its view is paused, if Device On is on (as
/// playback has it: an envelope may switch it off).
fn fetch(app: &mut App, device: DeviceId, log: bool) {
    if app
        .project()
        .device(device)
        .is_none_or(|(_, device)| !super::shown_on(app, device))
    {
        return;
    }
    let now = Instant::now();
    let Some(rows) = app.engine.monitor_table(device, now) else {
        return;
    };
    let messages = if log {
        app.engine
            .monitor_recent(device, LOG_LINES)
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let feed = match app.monitors.get(device) {
        Some(watch) => Feed::gathered(app, now, rows, messages, &watch.feed),
        None => Feed::gathered(app, now, rows, messages, &Feed::empty()),
    };
    let fresh = app.monitors.get(device).is_none();
    let watch = app.monitors.entry(device);
    if fresh {
        // Drops before this view opened are not its own.
        watch.drops_from = feed.dropped;
    }
    watch.feed = feed;
}

pub(crate) fn update(app: &mut App, action: Action) -> Task<Message> {
    match action {
        Action::Inspect(snapshot) => inspection::open(app, snapshot),
        Action::CopyInspection => return inspection::copy(app),
        Action::View(id, view) => change(app, id, |settings| settings.view = view),
        Action::Filter(id, filter) => {
            app.drafts.values.insert(DraftKey::Monitor(id), filter);
            app.monitors.entry(id).typed = Some(Instant::now());
        }
        Action::Submit(id) => commit(app, id),
        Action::Pause(id) => {
            if !paused(app, id) {
                // Freeze both views as they are now, so switching Table and Log while paused
                // shows the moment that was paused, not an empty view.
                fetch(app, id, true);
            }
            // Stored on the device, so ⌘Z takes the pause back.
            change(app, id, |settings| settings.paused = !settings.paused);
        }
        Action::Clear(id) => app.monitors.entry(id).clear(),
    }
    Task::none()
}

/// Land the filter's draft as one `SetMonitor` edit, and drop the draft.
pub(crate) fn commit(app: &mut App, id: DeviceId) {
    let key = DraftKey::Monitor(id);
    app.monitors.entry(id).typed = None;
    let Some(filter) = app.drafts.values.get(&key).cloned() else {
        return;
    };
    change(app, id, |settings| settings.filter = filter);
    app.drafts.forget(key);
}

/// The filter text the face shows and filters by: the draft while one is open.
fn filter_text<'a>(app: &'a App, id: DeviceId, stored: &'a str) -> &'a str {
    app.drafts
        .values
        .get(&DraftKey::Monitor(id))
        .map_or(stored, String::as_str)
}

/// Store a changed setting through the ordinary edit, then read at once so the face follows it.
fn change(app: &mut App, id: DeviceId, edit: impl FnOnce(&mut MonitorDevice)) {
    let Some((_, device)) = app.project().device(id) else {
        return;
    };
    let DeviceKind::Monitor(stored) = &device.kind else {
        return;
    };
    let mut settings = stored.clone();
    edit(&mut settings);
    if &settings == stored {
        return;
    }
    let (expanded, log) = (device.expanded, settings.view == MonitorView::Log);
    if crate::edit_actions::run_edit(
        app,
        Command::Edit(ProjectEdit::SetMonitor {
            device: id,
            settings,
        }),
    ) {
        read(app, id, expanded && log);
    }
}

// The view-model: what the face shows, as plain data, from a feed and this view's state.

/// One table row, as shown.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TableRow {
    pub(crate) snapshot: inspection::Snapshot,
    /// The Output the row's messages went to (shown on Group and Main Monitors).
    pub(crate) output: TrackId,
    pub(crate) address: String,
    /// What sent its latest message; the face names it from the project when it draws.
    pub(crate) source: Source,
    pub(crate) args: String,
    pub(crate) rate: String,
    pub(crate) count: u64,
    pub(crate) age: String,
    /// 1 just after the row's arguments changed, fading to 0 over `FADE_WINDOW`; 0 while paused.
    pub(crate) level: f32,
}

/// One log line, as shown.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct LogLine {
    pub(crate) snapshot: inspection::Snapshot,
    pub(crate) time: String,
    /// The Output the message went to (shown on Group and Main Monitors).
    pub(crate) output: TrackId,
    pub(crate) address: String,
    pub(crate) args: String,
    /// What sent it; the face names it from the project when it draws.
    pub(crate) source: Source,
}

/// The count a row shows after a Clear: what counted since `baseline`. A row below its baseline
/// (the engine's log started over) counts from zero.
fn counted(row: &AddressRow, baseline: &Baseline) -> u64 {
    if baseline.is_empty() {
        return row.count;
    }
    let from = baseline
        .get(&(row.output, row.address.clone()))
        .copied()
        .filter(|from| *from <= row.count);
    row.count - from.unwrap_or(0)
}

/// The rows that pass `settings`' filter and have sent since `baseline` (the counts at the last
/// Clear, empty when never cleared), each with its count from there, and the rate they add up to.
pub(crate) fn admitted<'f>(
    feed: &'f Feed,
    settings: &MonitorDevice,
    baseline: &Baseline,
) -> (Vec<(&'f AddressRow, u64)>, f32) {
    let rows: Vec<(&AddressRow, u64)> = feed
        .rows
        .iter()
        .filter(|row| settings.admits(&row.address))
        .map(|row| (row, counted(row, baseline)))
        .filter(|(_, count)| *count > 0)
        .collect();
    let rate = rows.iter().map(|(row, _)| row.rate).sum();
    (rows, rate)
}

/// One of `feed`'s rows as shown, with the `count` it shows.
pub(crate) fn table_row(feed: &Feed, row: &AddressRow, count: u64, paused: bool) -> TableRow {
    let age = feed.at.saturating_duration_since(row.last_seen);
    let lit = feed.at.saturating_duration_since(
        feed.changed
            .get(&(row.output, row.address.clone()))
            .copied()
            .unwrap_or(row.last_seen),
    );
    TableRow {
        snapshot: inspection::Snapshot {
            at: row.last_seen,
            address: row.address.clone(),
            args: row.last_args.clone(),
        },
        output: row.output,
        address: row.address.clone(),
        source: row.source,
        args: args_text(&row.last_args),
        rate: format!("{:.0}", row.rate),
        count,
        age: age_text(age),
        level: if paused {
            0.0
        } else {
            (1.0 - lit.as_secs_f32() / FADE_WINDOW.as_secs_f32()).clamp(0.0, 1.0)
        },
    }
}

/// The table: the `admitted` rows, as shown, and their rate.
pub(crate) fn table(
    feed: &Feed,
    settings: &MonitorDevice,
    baseline: &Baseline,
    paused: bool,
) -> (Vec<TableRow>, f32) {
    let (rows, rate) = admitted(feed, settings, baseline);
    let rows = rows
        .into_iter()
        .map(|(row, count)| table_row(feed, row, count, paused))
        .collect();
    (rows, rate)
}

/// The messages that pass the filter and were sent after `cleared`, newest first.
pub(crate) fn admitted_log<'f>(
    feed: &'f Feed,
    settings: &MonitorDevice,
    cleared: Option<Instant>,
) -> Vec<&'f (SentMessage, SystemTime)> {
    feed.log
        .iter()
        .filter(|(sent, _)| settings.admits(&sent.address) && cleared.is_none_or(|at| sent.at > at))
        .collect()
}

/// One message as its log line shows it, with local time `offset` seconds east of UTC.
pub(crate) fn log_line(sent: &SentMessage, wall: SystemTime, offset: i64) -> LogLine {
    LogLine {
        snapshot: inspection::Snapshot {
            at: sent.at,
            address: sent.address.clone(),
            args: sent.args.clone(),
        },
        time: clock_text(wall, offset),
        output: sent.output,
        address: sent.address.clone(),
        args: args_text(&sent.args),
        source: sent.source,
    }
}

/// The log, newest first: the `admitted_log`, as shown.
pub(crate) fn log(
    feed: &Feed,
    settings: &MonitorDevice,
    cleared: Option<Instant>,
    offset: i64,
) -> Vec<LogLine> {
    admitted_log(feed, settings, cleared)
        .into_iter()
        .map(|(sent, wall)| log_line(sent, *wall, offset))
        .collect()
}

/// Messages the tap dropped since this view opened or was cleared; None until there are any.
pub(crate) fn dropped(feed: &Feed, drops_from: u64) -> Option<u64> {
    let count = feed.dropped.saturating_sub(drops_from);
    (count > 0).then_some(count)
}

/// Arguments as the clip editor reads them (`control::argument_text`), space-separated. Text that would
/// read as a colour is in quotes, as a message has it, since here a colour is written the same way.
pub(crate) fn args_text(args: &[OscType]) -> String {
    use qtable_engine::model::{OscArgument, Rgba};
    args.iter()
        .map(|arg| match arg {
            OscType::Int(v) => crate::control::argument_text(&OscArgument::Int(*v)),
            OscType::Float(v) => crate::control::argument_text(&OscArgument::Float(*v)),
            OscType::String(v) if Rgba::parse(v).is_some() => format!("\"{v}\""),
            OscType::String(v) => crate::control::argument_text(&OscArgument::String(v.clone())),
            OscType::Bool(v) => crate::control::argument_text(&OscArgument::Bool(*v)),
            OscType::Color(v) => {
                let colour = Rgba([v.red, v.green, v.blue, v.alpha]);
                crate::control::argument_text(&OscArgument::Colour(colour))
            }
            OscType::Double(v) => qtable_engine::model::format_float(v, None),
            OscType::Long(v) => v.to_string(),
            OscType::Char(v) => v.to_string(),
            OscType::Nil => "nil".to_owned(),
            OscType::Inf => "inf".to_owned(),
            OscType::Blob(bytes) => format!("blob({})", bytes.len()),
            other => format!("{other:?}"),
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Time since a row's last message: milliseconds below a second, then seconds, minutes, hours.
pub(crate) fn age_text(age: std::time::Duration) -> String {
    let seconds = age.as_secs();
    match seconds {
        0 => format!("{} ms", age.as_millis()),
        1..=59 => format!("{seconds} s"),
        60..=3599 => format!("{} m", seconds / 60),
        _ => format!("{} h", seconds / 3600),
    }
}

/// `HH:MM:SS.mmm` for a wall-clock time `offset` seconds east of UTC.
pub(crate) fn clock_text(at: SystemTime, offset: i64) -> String {
    let since = at.duration_since(UNIX_EPOCH).unwrap_or_default();
    let day = (since.as_secs() as i64 + offset).rem_euclid(86_400);
    format!(
        "{:02}:{:02}:{:02}.{:03}",
        day / 3600,
        day / 60 % 60,
        day % 60,
        since.subsec_millis()
    )
}

/// Seconds east of UTC that the machine's local time is at `at`.
pub(crate) fn local_offset(at: SystemTime) -> i64 {
    #[cfg(unix)]
    {
        let seconds = at
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_secs() as libc::time_t);
        // SAFETY: `localtime_r` writes only into the `tm` it is given, which it fully
        // initialises on success; the zeroed value is never read otherwise.
        let mut local: libc::tm = unsafe { std::mem::zeroed() };
        if unsafe { libc::localtime_r(&seconds, &mut local) }.is_null() {
            return 0;
        }
        // `tm_gmtoff` is `c_long`: already i64 on 64-bit targets, narrower on 32-bit ones.
        #[allow(clippy::useless_conversion)]
        i64::from(local.tm_gmtoff)
    }
    #[cfg(not(unix))]
    {
        let _ = at;
        0
    }
}

/// Whether the Monitor on `track` names the Output of each message. A Group's or Main's
/// messages go to whichever Outputs their tracks route to, so one address sent to two Outputs is
/// two rows only the Output tells apart. An Output Monitor's column would hold one value, so it
/// has none; a Track Monitor has one only when its route reaches more than one Output.
pub(crate) fn shows_output(project: &Project, track: TrackId) -> bool {
    let Some(track) = project.track(track) else {
        return false;
    };
    match track.kind {
        TrackKind::Main | TrackKind::Group => true,
        TrackKind::Output => false,
        TrackKind::Track => project.resolved_route(track.id).len() > 1,
    }
}

/// An Output's name as the column shows it; empty when the Output is gone.
pub(crate) fn output_name(project: &Project, output: TrackId) -> String {
    project
        .destination(output)
        .map(|track| track.name.clone())
        .unwrap_or_default()
}

/// A column of the table or the log.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Column {
    Time,
    Address,
    Output,
    Source,
    Arguments,
    Rate,
    Count,
    Age,
}

impl Column {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Time => "Time",
            Self::Address => "Address",
            Self::Output => "Output",
            Self::Source => "Source",
            Self::Arguments => "Arguments",
            Self::Rate => "msg/s",
            Self::Count => "Count",
            Self::Age => "Age",
        }
    }

    /// Its width on the device's face; the address takes what is left.
    pub(crate) fn width(self) -> Length {
        Length::Fixed(match self {
            Self::Address => return Length::Fill,
            Self::Time => detail::MONITOR_TIME_WIDTH,
            Self::Output => detail::MONITOR_OUTPUT_WIDTH,
            Self::Source => detail::MONITOR_SOURCE_WIDTH,
            Self::Arguments => detail::MONITOR_ARGS_WIDTH,
            Self::Rate => detail::MONITOR_RATE_WIDTH,
            Self::Count => detail::MONITOR_COUNT_WIDTH,
            Self::Age => detail::MONITOR_AGE_WIDTH,
        })
    }

    /// Numbers stand at the right.
    fn right(self) -> bool {
        matches!(self, Self::Rate | Self::Count | Self::Age)
    }
}

/// The columns of `view`, in order. The table's Output column, where shown, and the source sit
/// after the address, and so do the log's, after the time.
pub(crate) fn columns_of(view: MonitorView, output: bool) -> Vec<Column> {
    use Column::*;
    let columns: &[Column] = match view {
        MonitorView::Table => &[Address, Output, Source, Arguments, Rate, Count, Age],
        MonitorView::Log => &[Time, Address, Output, Source, Arguments],
    };
    columns
        .iter()
        .copied()
        .filter(|column| output || *column != Output)
        .collect()
}

/// The headings of the table's columns, in order.
#[cfg(test)]
fn table_heads(output: bool) -> Vec<&'static str> {
    let columns = columns_of(MonitorView::Table, output);
    columns.into_iter().map(Column::label).collect()
}

/// The headings of the log's columns, in order.
#[cfg(test)]
fn log_heads(output: bool) -> Vec<&'static str> {
    let columns = columns_of(MonitorView::Log, output);
    columns.into_iter().map(Column::label).collect()
}

// The face.

/// The Monitor's body, hovered: the Info View says what its place in the chain shows.
fn shows<'a>(id: DeviceId, body: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    crate::info::region_about(
        body,
        move |_, _| Some((Id::MonitorShows, Some(crate::info::Subject::Monitor(id)))),
        Message::Info,
    )
}

pub(super) fn view<'a>(app: &'a App, device: &'a Device, location: View) -> Element<'a, Message> {
    let DeviceKind::Monitor(settings) = &device.kind else {
        return Space::new().into();
    };
    let idle = Watch::default();
    let watch = app.monitors.get(device.id).unwrap_or(&idle);
    // The face filters by what is typed, before it lands as an edit.
    let typed = filter_text(app, device.id, &settings.filter);
    let shown_settings = MonitorDevice {
        filter: typed.to_owned(),
        ..settings.clone()
    };
    let (shown, rate) = table(
        &watch.feed,
        &shown_settings,
        &watch.baseline,
        settings.paused,
    );
    if !device.expanded {
        return shows(
            device.id,
            container(theme_text(
                app,
                rate_text(rate),
                super::shown_on(app, device),
            ))
            .center(Length::Fill),
        );
    }
    let strip = strip(
        app,
        device,
        settings,
        typed,
        settings.paused,
        dropped(&watch.feed, watch.drops_from),
        location,
    );
    let output = app
        .project()
        .device(device.id)
        .is_some_and(|(track, _)| shows_output(app.project(), track.id));
    let body = match settings.view {
        MonitorView::Table => table_body(app, device, shown, output),
        MonitorView::Log => {
            let lines = log(
                &watch.feed,
                &shown_settings,
                watch.cleared,
                local_offset(SystemTime::now()),
            );
            log_body(app, device, lines, output)
        }
    };
    let body = shows(device.id, body);
    // The cell sits inside the body inset every device face keeps, so the device's width
    // stays `MONITOR_WIDTH`.
    container(device_layout::cell_with(
        app.theme,
        strip,
        detail::MONITOR_WIDTH - 2.0 * detail::DEVICE_BODY_INSET,
        Length::Fill,
        Some(body),
        false,
    ))
    .padding(detail::DEVICE_BODY_INSET)
    .height(Length::Fill)
    .into()
}

/// The collapsed face's readout. A rate that rounds to zero prints as "0", never "-0".
pub(crate) fn rate_text(rate: f32) -> String {
    let rounded = rate.round();
    format!("{} msg/s", if rounded == 0.0 { 0.0 } else { rounded })
}

fn theme_text<'a>(app: &App, label: String, enabled: bool) -> iced::widget::Text<'a> {
    device_layout::title_text(app.theme, label, enabled)
}

fn msg(action: Action) -> Message {
    Message::Device(ChainAction::Monitor(action))
}

/// The title strip: Table and Log, the filter, Pause, Clear, and the drop readout.
fn strip<'a>(
    app: &'a App,
    device: &'a Device,
    settings: &'a MonitorDevice,
    filter_text: &'a str,
    paused: bool,
    dropped: Option<u64>,
    location: View,
) -> Element<'a, Message> {
    let id = device.id;
    let controls = app.controls();
    let toggle = |name: &'static str,
                  help: Id,
                  label: &'static str,
                  width: f32,
                  lit: bool,
                  action: Action| {
        controls.toggle(
            Control::new(
                ControlId::action(location, name, ControlOwner::Device(id)),
                help,
                Toggle {
                    label: label.into(),
                },
            )
            .role(SizeRole::Fixed {
                width,
                height: detail::MONITOR_CONTROL_HEIGHT,
            })
            .lit(lit),
            msg(action),
        )
    };
    let table = settings.view == MonitorView::Table;
    let filter = controls.text(
        Control::new(
            ControlId::field(location, DraftKey::Monitor(id)),
            Id::MonitorFilter,
            TextKind {
                placeholder: "Filter".into(),
            },
        )
        .role(SizeRole::Strip),
        filter_text,
        move |text| msg(Action::Filter(id, text)),
        msg(Action::Submit(id)),
    );
    let tab = |name: &'static str,
               help: Id,
               label: &'static str,
               width: f32,
               lit: bool,
               action: Action| {
        (
            Control::new(
                ControlId::action(location, name, ControlOwner::Device(id)),
                help,
                ViewTab {
                    label: label.into(),
                },
            )
            .role(SizeRole::Fixed {
                width,
                height: detail::MONITOR_CONTROL_HEIGHT,
            })
            .lit(lit),
            msg(action),
        )
    };
    let tabs = controls.view_tabs([
        tab(
            "monitor-table",
            Id::MonitorView,
            "Table",
            detail::MONITOR_TABLE_WIDTH,
            table,
            Action::View(id, MonitorView::Table),
        ),
        tab(
            "monitor-log",
            Id::MonitorView,
            "Log",
            detail::MONITOR_LOG_WIDTH,
            !table,
            Action::View(id, MonitorView::Log),
        ),
    ]);
    // Clear acts once and never stays lit: a button.
    let clear = controls.button(
        Control::new(
            ControlId::action(location, "monitor-clear", ControlOwner::Device(id)),
            Id::MonitorClear,
            Button {
                face: Face::Text("Clear".into()),
                latched: false,
            },
        )
        .role(SizeRole::Fixed {
            width: detail::MONITOR_CLEAR_WIDTH,
            height: detail::MONITOR_CONTROL_HEIGHT,
        }),
        msg(Action::Clear(id)),
    );
    let mut strip = row![
        tabs,
        container(filter).width(Length::Fill),
        toggle(
            "monitor-pause",
            Id::MonitorPause,
            "Pause",
            detail::MONITOR_PAUSE_WIDTH,
            paused,
            Action::Pause(id)
        ),
        clear,
    ]
    .spacing(detail::CONTROL_GAP)
    .align_y(iced::Alignment::Center)
    .height(Length::Fill);
    if let Some(count) = dropped {
        strip = strip.push(theme_text(
            app,
            format!("{count} dropped"),
            super::shown_on(app, device),
        ));
    }
    // Clear ends 3 pt inside the cell's edge, as the strip's start does.
    container(strip)
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(iced::Padding {
            right: detail::DEVICE_CELL_PADDING,
            ..Default::default()
        })
        .into()
}

/// A column's text, clipped to its width, in the row's ink. The Triggers table shares it.
pub(super) fn column_text<'a>(
    label: String,
    ink: Color,
    width: Length,
    right: bool,
) -> Element<'a, Message> {
    let label = text(label)
        .size(detail::TEXT_SIZE)
        .color(ink)
        .wrapping(text::Wrapping::None);
    let label = if right {
        label
            .align_x(iced::alignment::Horizontal::Right)
            .width(Length::Fill)
    } else {
        label
    };
    container(label).width(width).clip(true).into()
}

/// The column heads: dim text with the section heading's 1 px rule under the row.
pub(super) fn heading<'a>(
    app: &App,
    columns: Vec<(&'static str, Length, bool)>,
) -> Element<'a, Message> {
    let ink = app.theme.label_ink;
    let heads = row(columns.into_iter().map(|(label, width, right)| {
        let label = text(label)
            .size(detail::HEADING_TEXT_SIZE)
            .color(ink)
            .wrapping(text::Wrapping::None);
        let label = if right {
            label
                .align_x(iced::alignment::Horizontal::Right)
                .width(Length::Fill)
        } else {
            label
        };
        container(label).width(width).clip(true).into()
    }))
    .spacing(detail::CONTROL_GAP)
    .height(detail::DEVICE_HEADING_ROW);
    column![
        heads,
        crate::control::rule::rule_sized(
            &app.theme,
            crate::control::rule::Axis::Horizontal,
            crate::control::rule::Level::Group,
            detail::DEVICE_CELL_EDGE,
        ),
    ]
    .into()
}

fn rows<'a>(
    app: &App,
    lines: Vec<Element<'a, Message>>,
    head: Element<'a, Message>,
) -> Element<'a, Message> {
    scrolled_rows(app.theme.pixels, lines, head, None)
}

/// The heading over the rows, which scroll under it; `id` names the scrollable, so a face can
/// scroll it to a row.
pub(super) fn scrolled_rows<'a>(
    pixels: crate::control::pixels::Pixels,
    lines: Vec<Element<'a, Message>>,
    head: Element<'a, Message>,
    id: Option<iced::widget::Id>,
) -> Element<'a, Message> {
    let lines = column(lines)
        .spacing(detail::DEVICE_ROW_GAP)
        .padding(iced::Padding {
            right: detail::DEVICE_SCROLL_GUTTER,
            ..Default::default()
        });
    let list = crate::control::viewport::scrolled(pixels, lines, |shown| {
        let list = scrollable(shown)
            .direction(scrollable::Direction::Vertical(detail::scrollbar()))
            .width(Length::Fill)
            .height(Length::Fill);
        match id {
            Some(id) => list.id(id),
            None => list,
        }
    });
    column![head, list,]
        .spacing(detail::DEVICE_ROW_GAP)
        .height(Length::Fill)
        .into()
}

/// The namer for the Monitor `device`: its track's strip decides whether names lead with the
/// track.
fn monitor_names<'a>(app: &'a App, device: &Device) -> crate::source_name::Namer<'a> {
    let track = app
        .project()
        .device(device.id)
        .map_or(TrackId(0), |(track, _)| track.id);
    crate::source_name::Namer::for_strip(app.project(), track)
}

/// A source's name, cut at its end with an ellipsis to fit its column.
fn source_text(names: &crate::source_name::Namer<'_>, source: Source) -> String {
    use crate::control::measure::{self, Face};
    measure::fit_ellipsis(
        &names.name(source),
        detail::MONITOR_SOURCE_WIDTH,
        Face::canvas(detail::TEXT_SIZE as f32),
    )
}

/// A row that reveals its source on a left click (the pointer says so), where the source is still
/// in the project; a source that has gone, or an Output's own send, leaves the row plain.
fn revealing<'a>(
    names: &crate::source_name::Namer<'_>,
    source: Source,
    line: Element<'a, Message>,
) -> Element<'a, Message> {
    if !names.exists(source) {
        return line;
    }
    mouse_area(line)
        .on_press(Message::Device(ChainAction::RevealSource(source)))
        .interaction(iced::mouse::Interaction::Pointer)
        .into()
}

/// How the table and the log draw their lines, for the device's face and the left column's
/// Monitor view: the columns, whose names lead with what, and whether the text is lit.
pub(crate) struct Lines<'a> {
    pub(crate) app: &'a App,
    pub(crate) columns: Vec<(Column, Length)>,
    /// The width the address is cut to at its start, so its end shows; None clips its end.
    pub(crate) address_room: Option<f32>,
    pub(crate) on: bool,
    pub(crate) names: crate::source_name::Namer<'a>,
}

impl<'a> Lines<'a> {
    /// The device's face: every column of `view` at its own width.
    fn of_device(app: &'a App, device: &Device, view: MonitorView, output: bool) -> Self {
        Self {
            app,
            columns: columns_of(view, output)
                .into_iter()
                .map(|column| (column, column.width()))
                .collect(),
            address_room: None,
            on: super::shown_on(app, device),
            names: monitor_names(app, device),
        }
    }

    fn ink(&self) -> Color {
        if self.on {
            self.app.theme.control_foreground
        } else {
            self.app.theme.text_disabled
        }
    }

    pub(crate) fn head(&self) -> Element<'a, Message> {
        heading(
            self.app,
            self.columns
                .iter()
                .map(|(column, width)| (column.label(), *width, column.right()))
                .collect(),
        )
    }

    fn address(&self, address: String) -> String {
        use crate::control::measure::{self, Face};
        match self.address_room {
            Some(room) => {
                measure::fit_ellipsis_start(&address, room, Face::canvas(detail::TEXT_SIZE as f32))
            }
            None => address,
        }
    }

    /// A line of `cell`'s text in each column, which a left click reveals the source of and a
    /// right click inspects.
    fn line(
        &self,
        source: Source,
        snapshot: inspection::Snapshot,
        ink: Color,
        mut cell: impl FnMut(Column) -> String,
    ) -> Element<'a, Message> {
        let cells = row(self
            .columns
            .iter()
            .map(|(column, width)| column_text(cell(*column), ink, *width, column.right())))
        .spacing(detail::CONTROL_GAP)
        .height(detail::DEVICE_LABEL_ROW);
        mouse_area(revealing(&self.names, source, cells.into()))
            .on_right_press(msg(Action::Inspect(snapshot)))
            .into()
    }

    pub(crate) fn table_line(&self, mut line: TableRow) -> Element<'a, Message> {
        let ink = if self.on {
            theme::blend(self.ink(), self.app.theme.orange_vu_meter, line.level)
        } else {
            self.ink()
        };
        let snapshot = line.snapshot.clone();
        self.line(line.source, snapshot, ink, |column| match column {
            Column::Time => String::new(),
            Column::Address => self.address(std::mem::take(&mut line.address)),
            Column::Output => output_name(self.app.project(), line.output),
            Column::Source => source_text(&self.names, line.source),
            Column::Arguments => std::mem::take(&mut line.args),
            Column::Rate => std::mem::take(&mut line.rate),
            Column::Count => line.count.to_string(),
            Column::Age => std::mem::take(&mut line.age),
        })
    }

    pub(crate) fn log_line(&self, mut line: LogLine) -> Element<'a, Message> {
        let snapshot = line.snapshot.clone();
        self.line(line.source, snapshot, self.ink(), |column| match column {
            Column::Time => std::mem::take(&mut line.time),
            Column::Address => self.address(std::mem::take(&mut line.address)),
            Column::Output => output_name(self.app.project(), line.output),
            Column::Source => source_text(&self.names, line.source),
            Column::Arguments => std::mem::take(&mut line.args),
            Column::Rate | Column::Count | Column::Age => String::new(),
        })
    }
}

/// Tags a capture's row (`inspection::capture_row`); every other build draws it as it is.
fn tagged<'a>(
    app: &App,
    device: DeviceId,
    arguments: usize,
    line: Element<'a, Message>,
) -> Element<'a, Message> {
    #[cfg(any(test, feature = "dev-hooks"))]
    let line = inspection::capture_row(app, device, arguments == 193, line);
    #[cfg(not(any(test, feature = "dev-hooks")))]
    let _ = (app, device, arguments);
    line
}

fn table_body<'a>(
    app: &'a App,
    device: &'a Device,
    shown: Vec<TableRow>,
    output: bool,
) -> Element<'a, Message> {
    let lines = Lines::of_device(app, device, MonitorView::Table, output);
    let built = shown
        .into_iter()
        .map(|line| {
            let arguments = line.snapshot.args.len();
            tagged(app, device.id, arguments, lines.table_line(line))
        })
        .collect();
    rows(app, built, lines.head())
}

fn log_body<'a>(
    app: &'a App,
    device: &'a Device,
    shown: Vec<LogLine>,
    output: bool,
) -> Element<'a, Message> {
    let lines = Lines::of_device(app, device, MonitorView::Log, output);
    let built = shown
        .into_iter()
        .map(|line| {
            let arguments = line.snapshot.args.len();
            tagged(app, device.id, arguments, lines.log_line(line))
        })
        .collect();
    rows(app, built, lines.head())
}

#[cfg(test)]
mod tests;
