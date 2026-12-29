//! The meter's popup, opened by a right-click on a strip's meter (decided 2026-12-02 on a hand trial: "bring
//! back the pop-up, but put it behind a right-click"; it had been cut on 2026-12-01 as the
//! Monitor's job). A left click still only clears the dropped mark, and hovering does nothing.
//!
//! What it shows depends on what lies under the pointer:
//!
//! - **An address band** (Address bands): that band's address, and only that address's
//!   information: whether it sends events or parameters, its rate over the last second, the age
//!   of its last send, how many it has sent, and the arguments of the latest message. "Other"
//!   says what it folds in: every address past the sixteen that have a band.
//! - **Anything else** (Peak and flow, Score, or a click beside the bands): an overview of
//!   the strip, from what the meter feed already carries: its state, rate, last send, counts by
//!   kind, drops, and, when the feed holds a table of addresses, how many there are and the
//!   busiest.
//!
//! It builds from the control layer's popup pieces (`control::menu`: the framed panel, rows,
//! separators and placement), takes the one overlay slot, and closes as the other popups do: a
//! click outside, Escape, or the strip going away. Its rows are read from the engine's snapshot
//! each frame it is open; closed, it costs nothing.
use crate::app::App;
use crate::control::measure::{self, Face};
use crate::control::menu::{self, Anchor};
use crate::control::meter::{Ink, MeterState};
use crate::device_chain::monitor_face::{age_text, args_text};
use crate::messages::Message;
use crate::style::detail::TEXT_SIZE;
use iced::widget::column;
use iced::{Element, Length, Point, Size};
use qtable_engine::meter::{Arg, Band, LastArgs, MeterKind, StripMeter};
use qtable_engine::model::{OscArgument, Rgba, TrackId};
use qtable_engine::sent::{MessageKind, OscColor, OscType};
use qtable_engine::source::Source;
use std::sync::Arc;
use std::time::Instant;

/// The panel's width, frame included: room for a typical address and its readings.
pub(crate) const WIDTH: f32 = 280.0;

/// What the popup is about.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Target {
    /// The whole strip.
    Overview,
    /// One address's band. Followed by address, not by place, as the bands themselves are.
    Address(Arc<str>),
    /// The folded band past the sixteen addresses.
    Other,
}

/// The open popup: where it appears, whose meter it is, what it is about. GUI session state.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Open {
    pub at: Point,
    pub strip: TrackId,
    pub target: Target,
}

/// One line of the popup, as data, so its content is tested apart from how it draws.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Line {
    /// The popup's title: an address, "Other" or a strip's name.
    Heading(String),
    /// A reading: a dim label, and its value at the right.
    Value {
        label: &'static str,
        value: String,
    },
    /// A dim line of explanation.
    Note(String),
    /// The column titles of the address table.
    TableHeader,
    /// One address of the table: what the strip last sent to it.
    Address(AddressRow),
    Separator,
}

/// One row of the overview's table (the mockups' "closer look", 2026-12-01): an address, the
/// type tag of its latest message, whether it sends events or parameters, its rate over the last
/// second, and the first number or colour of its latest message.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct AddressRow {
    pub address: String,
    pub tag: String,
    pub kind: &'static str,
    pub rate: String,
    pub last: String,
    /// What sent its latest message, named (`source_name`); empty on the folded row.
    pub source: String,
    /// The source a click on the row reveals; None on the folded "other" row, and where the
    /// source has gone (`limit_reveal`).
    pub reveal: Option<Source>,
    /// The folded "other" row, which is a sum of unlike things.
    pub other: bool,
}

/// A right-click on `strip`'s meter, on its `band`th band (left to right) when it draws bands:
/// open the popup there, at the pointer.
pub(crate) fn open(app: &mut App, strip: TrackId, band: Option<usize>) {
    let target = band
        .filter(|_| app.meters_draw_bands())
        .and_then(|index| app.meter_bands.target(strip, index))
        .unwrap_or(Target::Overview);
    app.open_overlay(crate::overlay::Overlay::MeterPopup(Open {
        at: app.cursor,
        strip,
        target,
    }));
}

/// Tell the engine which strip's address table to keep: the strip of the open popup, so Peak and
/// flow can list addresses too, and none otherwise, so a closed popup costs the feed nothing.
/// Opening starts that table afresh under Peak and flow, and leaves the other kinds' tables alone, as
/// the meters draw from them; a new project revision names the lanes again (a group's
/// tracks may have moved, a new engine starts with none). Runs after every update.
pub(crate) fn sync_focus(app: &mut App) {
    let wanted = match &app.overlay {
        Some(crate::overlay::Overlay::MeterPopup(open)) => {
            Some((open.strip, app.project_revision()))
        }
        _ => None,
    };
    if wanted != app.meter_focus {
        app.engine.set_meter_focus(wanted.map(|(strip, _)| strip));
        app.meter_focus = wanted;
    }
}

/// Whether the popup's strip is still in the project.
pub(crate) fn still_valid(app: &App, open: &Open) -> bool {
    app.project().track_facts(open.strip).is_some()
}

// ---- content ----

/// Messages per second, to one decimal below ten and whole above, with no trailing zero.
pub(crate) fn rate_number(rate: f32) -> String {
    let rate = if rate.is_finite() { rate.max(0.0) } else { 0.0 };
    let text = if rate < 10.0 {
        format!("{rate:.1}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_owned()
    } else {
        format!("{rate:.0}")
    };
    if text.is_empty() {
        "0".to_owned()
    } else {
        text
    }
}

/// The rate with its unit.
pub(crate) fn rate_text(rate: f32) -> String {
    format!("{} /s", rate_number(rate))
}

fn ago(last: Option<Instant>, now: Instant) -> String {
    last.map_or_else(
        || "never".to_owned(),
        |at| format!("{} ago", age_text(now.saturating_duration_since(at))),
    )
}

fn kind_text(kind: MessageKind) -> &'static str {
    match kind {
        MessageKind::Event => "Event",
        MessageKind::Parameter => "Parameter",
    }
}

/// A message's first arguments as the Monitor writes them, and how many more there were.
fn arguments_text(args: &LastArgs) -> String {
    if args.total() == 0 {
        return "none".to_owned();
    }
    let shown: Vec<OscType> = args
        .shown()
        .iter()
        .map(|arg| match arg {
            Arg::Int(v) => OscType::Int(*v),
            Arg::Long(v) => OscType::Long(*v),
            Arg::Float(v) => OscType::Float(*v),
            Arg::Double(v) => OscType::Double(*v),
            Arg::Bool(v) => OscType::Bool(*v),
            Arg::Text(text) if text.is_cut() => OscType::String(format!("{}…", text.as_str())),
            Arg::Text(text) => OscType::String(text.as_str().to_owned()),
            Arg::Colour(Rgba([red, green, blue, alpha])) => OscType::Color(OscColor {
                red: *red,
                green: *green,
                blue: *blue,
                alpha: *alpha,
            }),
            Arg::Other => OscType::String("?".to_owned()),
        })
        .collect();
    let more = args.total() - shown.len();
    let text = args_text(&shown);
    if more > 0 {
        format!("{text} +{more}")
    } else {
        text
    }
}

fn value(label: &'static str, value: impl Into<String>) -> Line {
    Line::Value {
        label,
        value: value.into(),
    }
}

/// The band's own readings: what the address sends, what sent it last, how often, when last,
/// how much, and what. `source` names the band's source; None on the folded "other" band,
/// which holds several.
fn band_lines(band: &Band, now: Instant, source: Option<&dyn Fn(Source) -> String>) -> Vec<Line> {
    let mut lines = vec![
        value("Sends", kind_text(band.kind)),
        value("Tag", band.last_args.tag()),
    ];
    if let Some(name) = source {
        lines.push(value("Source", name(band.source)));
    }
    lines.extend([
        value("Rate", rate_text(band.rate)),
        value("Last send", ago(Some(band.last_send), now)),
        value("Total sent", band.count.to_string()),
        value("Latest", arguments_text(&band.last_args)),
    ]);
    lines
}

/// The popup's lines for `strip`, named `name`, in `state`, as of `now`. `meter` is what the
/// engine says it has sent (`None` before its first send). `source` names a send's source for
/// this strip (`source_name::Namer`). `since_opened` where its table began as the popup opened.
pub(crate) fn lines(
    name: &str,
    state: MeterState,
    meter: Option<&StripMeter>,
    target: &Target,
    since_opened: bool,
    now: Instant,
    source: &dyn Fn(Source) -> String,
) -> Vec<Line> {
    match target {
        Target::Address(address) => {
            let band = meter.and_then(|m| m.bands.iter().find(|band| band.address == *address));
            let mut lines = vec![Line::Heading(address.to_string()), Line::Separator];
            match band {
                Some(band) => lines.extend(band_lines(band, now, Some(source))),
                None => lines.push(Line::Note(
                    "Not listed now: it has been quiet for a while.".to_owned(),
                )),
            }
            lines
        }
        Target::Other => {
            let mut lines = vec![
                Line::Heading("Other".to_owned()),
                Line::Note("Every address past the sixteen with a band, folded together.".into()),
                Line::Separator,
            ];
            match meter.and_then(|m| m.other.as_ref()) {
                Some(other) => lines.extend(band_lines(other, now, None)),
                None => lines.push(Line::Note("Nothing folded now.".to_owned())),
            }
            lines
        }
        Target::Overview => overview(name, state, meter, since_opened, source),
    }
}

/// The first number of a band's latest message in its shortest decimals (`0.35`, `60`): the feed
/// keeps it as a float whatever the wire type was, so no decimals are added to a whole number. A
/// colour sent in one argument, where that comes first, as a message writes it (`#C9A625`, and
/// `#C9A62580` where it is not opaque).
fn last_text(band: &Band) -> String {
    let mut shown = band.last_args.shown().iter();
    let first = shown.find(|arg| !matches!(arg, Arg::Text(_) | Arg::Other));
    if let Some(Arg::Colour(colour)) = first {
        return crate::control::argument_text(&OscArgument::Colour(*colour));
    }
    band.last_value
        .filter(|v| v.is_finite())
        .map_or_else(String::new, |v| v.to_string())
}

fn address_row(band: &Band, other: bool, source: &dyn Fn(Source) -> String) -> AddressRow {
    AddressRow {
        address: if other {
            "other".to_owned()
        } else {
            band.address.to_string()
        },
        tag: band.last_args.tag(),
        kind: match band.kind {
            MessageKind::Event => "event",
            MessageKind::Parameter => "param",
        },
        rate: rate_number(band.rate),
        last: last_text(band),
        source: if other {
            String::new()
        } else {
            source(band.source)
        },
        reveal: (!other).then_some(band.source),
        other,
    }
}

/// The strip's overview, after the mockups' closer look: its name, one muted line (its state,
/// and how many events and parameter sends it makes a second), and a table with one row for each
/// address, in address order, then "other". The addresses come from the feed's table: kept
/// for every strip under Address bands and Score, and for this strip while its popup is
/// open under Peak and flow (`Engine::set_meter_focus`), so what it lists there was sent since the
/// popup opened: `since_opened`, which only an empty table says.
fn overview(
    name: &str,
    state: MeterState,
    meter: Option<&StripMeter>,
    since_opened: bool,
    source: &dyn Fn(Source) -> String,
) -> Vec<Line> {
    let recent = meter.map_or(0, |m| m.recent);
    let events = meter.map_or(0, |m| m.recent_events).min(recent);
    let mut summary = vec![
        match state.ink {
            Ink::Off => "off",
            Ink::Nowhere => "sends nowhere",
            Ink::Sending if recent > 0 => "sending",
            Ink::Sending => "quiet",
        }
        .to_owned(),
    ];
    let faults = state.fault_cell();
    if faults.deferring {
        summary.push("over budget".to_owned());
    }
    if faults.dropped {
        summary.push("dropped sends".to_owned());
    }
    let mut summary = summary.join(" \u{b7} ");
    if state.ink != Ink::Off {
        summary.push_str(&format!(
            " \u{b7} {events} events/s, {} parameter sends/s",
            recent - events
        ));
    }
    let mut lines = vec![
        Line::Heading(name.to_owned()),
        Line::Note(summary),
        Line::Separator,
    ];
    let rows: Vec<AddressRow> = meter.map_or_else(Vec::new, |m| {
        m.bands
            .iter()
            .map(|band| address_row(band, false, source))
            .chain(m.other.iter().map(|band| address_row(band, true, source)))
            .collect()
    });
    if rows.is_empty() {
        let empty = if since_opened {
            "Nothing sent since this opened."
        } else {
            "Nothing heard yet."
        };
        lines.push(Line::Note(empty.to_owned()));
    } else {
        lines.push(Line::TableHeader);
        lines.extend(rows.into_iter().map(Line::Address));
    }
    lines
}

/// Keeps a row's reveal only where `exists` says its source is still there, so a row whose source
/// has gone, and the folded row, take no click.
pub(crate) fn limit_reveal(lines: &mut [Line], exists: &dyn Fn(Source) -> bool) {
    for line in lines {
        if let Line::Address(row) = line {
            row.reveal = row.reveal.filter(|source| exists(*source));
        }
    }
}

/// The lines for the open popup, read from the app's project and snapshot.
pub(crate) fn open_lines(app: &App, open: &Open, now: Instant) -> Vec<Line> {
    let project = app.project();
    let name = project
        .track_facts(open.strip)
        .map(|facts| facts.name.to_owned())
        .unwrap_or_default();
    let state = crate::meter_state::state(
        project,
        &crate::meter_state::Reports::of(&app.snapshot),
        &app.meter_cleared,
        open.strip,
    );
    let namer = crate::source_name::Namer::for_strip(project, open.strip);
    let mut lines = lines(
        &name,
        state,
        app.snapshot.meters.strip(open.strip),
        &open.target,
        app.engine.meter_kind() == MeterKind::PeakFlow,
        now,
        &|source| namer.name(source),
    );
    limit_reveal(&mut lines, &|source| namer.exists(source));
    lines
}

// ---- drawing ----

/// The panel's height around `lines`.
pub(crate) fn height(pixels: crate::control::pixels::Pixels, lines: &[Line]) -> f32 {
    let separators = lines
        .iter()
        .filter(|l| matches!(l, Line::Separator))
        .count();
    menu::panel_height(
        pixels,
        menu::content_height(lines.len() - separators, separators),
    )
}

/// The table's columns after the address, with their widths (px): type tag, kind, rate, last (at
/// least: `last_width`).
const TAG_W: f32 = 62.0;
const KIND_W: f32 = 38.0;
const RATE_W: f32 = 34.0;
const LAST_W: f32 = 44.0;
/// The overview's width, frame included: the address column gets what the others leave (about
/// 170 px, an address such as `/stage/pad/cutoff` whole).
pub(crate) const TABLE_WIDTH: f32 = 400.0;

/// The SOURCE column's narrowest and widest: it takes what its longest name needs between them,
/// and a longer name is cut at its end.
const SOURCE_MIN: f32 = 56.0;
const SOURCE_MAX: f32 = 170.0;

/// The widest of what `text` picks from the rows of `lines`, and `least` at least.
fn widest(lines: &[Line], least: f32, text: impl Fn(&AddressRow) -> &str) -> f32 {
    let face = Face::canvas(TEXT_SIZE as f32);
    lines
        .iter()
        .filter_map(|line| match line {
            Line::Address(row) => Some(measure::width(text(row), face)),
            _ => None,
        })
        .fold(least, f32::max)
        .ceil()
}

/// The SOURCE column's width for `lines`: as wide as the longest name there, within its bounds.
pub(crate) fn source_width(lines: &[Line]) -> f32 {
    widest(lines, SOURCE_MIN, |row| &row.source).min(SOURCE_MAX)
}

/// The LAST column's width for `lines`: wider only where a colour there needs it, as a colour with
/// its end cut off is another colour. A number is cut as before.
fn last_width(lines: &[Line]) -> f32 {
    widest(lines, LAST_W, |row| {
        if row.last.starts_with('#') {
            &row.last
        } else {
            ""
        }
    })
}

/// The panel's width: the table's, widened by what its SOURCE and LAST columns need, or the single
/// address's.
pub(crate) fn width(lines: &[Line]) -> f32 {
    if lines
        .iter()
        .any(|l| matches!(l, Line::TableHeader | Line::Address(_)))
    {
        TABLE_WIDTH + source_width(lines) + menu::COLUMN_GAP + last_width(lines) - LAST_W
    } else {
        WIDTH
    }
}

fn cell(text: impl Into<String>, width: Option<f32>, right: bool) -> menu::Cell {
    menu::Cell {
        text: text.into(),
        width,
        right,
    }
}

fn line_view<'a>(
    theme: &crate::control::Theme,
    line: &Line,
    panel: f32,
    [source_w, last_w]: [f32; 2],
) -> Element<'a, Message> {
    let face = Face::canvas(TEXT_SIZE as f32);
    let room = menu::row_room(panel);
    match line {
        Line::Heading(title) => menu::heading(theme, fit(title, room, face)),
        Line::Value { label, value } => {
            // The label keeps its width and a gap; the value takes the rest.
            let left = room - measure::width(label, face) - 8.0;
            menu::readout(theme, label, fit(value, left.max(0.0), face))
        }
        Line::Note(note) => menu::note(theme, note.clone()),
        Line::TableHeader => menu::columns(
            theme,
            vec![
                cell("ADDRESS", None, false),
                cell("SOURCE", Some(source_w), false),
                cell("TAG", Some(TAG_W), false),
                cell("KIND", Some(KIND_W), false),
                cell("/S", Some(RATE_W), true),
                cell("LAST", Some(last_w), true),
            ],
            true,
            false,
        ),
        Line::Address(row) => {
            let fixed = source_w + TAG_W + KIND_W + RATE_W + last_w + 5.0 * menu::COLUMN_GAP;
            let address = fit(&row.address, (room - fixed).max(0.0), face);
            menu::table_row(
                theme,
                vec![
                    cell(address, None, false),
                    cell(fit(&row.source, source_w, face), Some(source_w), false),
                    cell(fit(&row.tag, TAG_W, face), Some(TAG_W), false),
                    cell(row.kind, Some(KIND_W), false),
                    cell(fit(&row.rate, RATE_W, face), Some(RATE_W), true),
                    cell(fit(&row.last, last_w, face), Some(last_w), true),
                ],
                row.other,
                row.reveal.map(|source| {
                    Message::Device(crate::device_chain::Action::RevealSource(source))
                }),
            )
        }
        Line::Separator => menu::separator(theme),
    }
}

/// An address is cut in the middle so its last segment stays (decided 2026-12-02); other
/// text is cut at its end.
fn fit(text: &str, room: f32, face: Face) -> String {
    if text.starts_with('/') {
        measure::fit_address(text, room, face)
    } else {
        measure::fit_ellipsis(text, room, face)
    }
}

/// The popup over the window: a click anywhere outside closes it.
pub(crate) fn view<'a>(app: &App, open: Open) -> Element<'a, Message> {
    let lines = open_lines(app, &open, Instant::now());
    let size = Size::new(width(&lines), height(app.theme.pixels, &lines));
    let theme = app.theme;
    menu::layer(Anchor::point(open.at), Message::CloseOverlay, move || {
        let columns = [source_width(&lines), last_width(&lines)];
        let views = lines
            .iter()
            .map(|line| line_view(&theme, line, size.width, columns));
        let panel =
            menu::panel(column(views), size.width, &theme).height(Length::Fixed(size.height));
        (panel.into(), size)
    })
}

#[cfg(any(test, feature = "dev-hooks"))]
pub(crate) mod capture;
#[cfg(test)]
mod tests;
