//! The one lane presentation model: every lane of a clip, event or envelope, as a row with a
//! height, a header and (for envelopes) its curve. Both clip editor views and the lane traits
//! of the event lanes work read this; nothing here draws or edits (`polyline` only shapes the path a view strokes).
//!
//! Event rows follow device/definition order, then the clip's message lanes, then its envelopes,
//! each in stored order. Generated rows need no clip lane; selection and edits keep their stable
//! EventRef, and a message row its clip-local key.
use super::event_timeline_math::{ENVELOPE_LANE_HEIGHT, EVENT_LANE_HEIGHT};
use super::lane_row::Row;
use super::point_gesture::{Lane as PointLane, Plot};
use crate::parameter_gesture::{AutomationState, Effective, effective_in};
use iced::Point;
use iced::widget::canvas::Path;
use qtable_engine::model::{
    ArgumentRef, Axis, BeatTime, Breakpoint, Clip, DeviceId, FieldInfo, FieldRef, HitRef,
    HitValues, LaneNumber, LaneNumbers, MessagePath, OscAddress, ParameterKind, ParameterSpec,
    Project, TrackId, Unit, format_float,
};

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum RowKind {
    /// A row of hits: a generated Surface event row, or one of the clip's message lanes. `index`
    /// adapts an event row to `Clip::lane_refs` when present; a message row has none.
    Event {
        index: Option<usize>,
        reference: HitRef,
    },
    Envelope(std::rc::Rc<EnvelopeRow>),
    /// A Triggers device's rows as one lane (`group`).
    Group(std::rc::Rc<GroupRow>),
}

impl RowKind {
    /// The lane this row shows, as selections name it.
    pub(crate) fn identity(&self) -> super::event_editor::lanes::Identity {
        match self {
            Self::Event { reference, .. } => {
                super::event_editor::lanes::Identity::of_hit(reference)
            }
            Self::Envelope(e) => super::event_editor::lanes::Identity::Envelope(e.target.clone()),
            // A header action on the group addresses its first row, a generated event lane.
            Self::Group(g) => super::event_editor::lanes::Identity::Event(
                g.entries
                    .first()
                    .expect("a group holds at least one row")
                    .reference
                    .clone(),
            ),
        }
    }

    /// Every lane this row shows: its one lane, or each row of a group.
    pub(crate) fn identities(&self) -> Vec<super::event_editor::lanes::Identity> {
        match self {
            Self::Group(g) => g
                .entries
                .iter()
                .map(|e| super::event_editor::lanes::Identity::Event(e.reference.clone()))
                .collect(),
            _ => vec![self.identity()],
        }
    }

    /// The group this row is, if it is one.
    pub(crate) fn group(&self) -> Option<&GroupRow> {
        match self {
            Self::Group(g) => Some(g),
            _ => None,
        }
    }
}

/// What an envelope lane needs to draw and label itself, resolved once per model build.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct EnvelopeRow {
    pub target: ArgumentRef,
    pub field: FieldRef,
    /// What the lane's points hold, and which of their numbers this row draws; `axis`, `min` and
    /// `max` are that one's.
    pub row: Row,
    pub axis: Axis,
    pub min: f64,
    pub max: f64,
    /// Enum option labels, or Off and On for a Toggle; empty for numbers.
    pub labels: Vec<String>,
    /// The argument's control on its device; `None` when the device no longer answers for it.
    pub control: Option<qtable_engine::model::Control>,
    pub points: Vec<Breakpoint>,
    /// The argument's output Threshold; Draw Mode's freehand thinning tolerates this much.
    pub threshold: f64,
    /// Every number's own, in the lane's order; `threshold` is the shown one's.
    pub thresholds: Vec<f64>,
    /// The lane has its own loop region, so the overview shows it read-only.
    pub region: Option<qtable_engine::model::region::Region>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct LaneRow {
    /// Index in the complete mixed lane list (`lanes::displayed`), retained by filtered views; a
    /// group's is its first row's.
    pub source: usize,
    pub kind: RowKind,
    /// The device in parent ink; empty when it no longer resolves. A message row's arguments,
    /// which its header also draws in parent ink.
    pub device: String,
    /// The event or argument name; a message row's address (`abs /path` when absolute).
    pub name: String,
    /// Each hit holds its own values, as a Surface's event's do. False where the lane's owner
    /// holds the message whole: a message lane, a Triggers row, a Probe's event.
    pub holds_values: bool,
    /// The list row this lane shows inside an opened group, drawn indented under it.
    pub nested: Option<GroupEntry>,
    /// A message row that reads a Surface value its track doesn't have (`{target.gone}`): its
    /// hits send nothing, and its header and hits are drawn in the notice ink.
    pub dangling: bool,
    /// Top edge, from the first lane's top.
    pub top: f32,
    pub height: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct LaneModel {
    pub rows: Vec<LaneRow>,
}

/// A single selected clip's immutable presentation, shared by both canvas views.
/// Live values, selection and playhead deliberately stay outside this revision cache.
#[derive(Default)]
pub(crate) struct ModelCache(std::cell::RefCell<Option<CachedModel>>);

struct CachedModel {
    key: (super::event_editor::ClipKey, u64),
    clip: std::rc::Rc<Clip>,
    model: std::rc::Rc<LaneModel>,
    events: std::rc::Rc<LaneModel>,
}

impl ModelCache {
    pub(crate) fn get(
        &self,
        project: &Project,
        key: super::event_editor::ClipKey,
        revision: u64,
        clip: &Clip,
    ) -> (std::rc::Rc<Clip>, std::rc::Rc<LaneModel>) {
        let mut cached = self.0.borrow_mut();
        if cached.as_ref().is_none_or(|c| c.key != (key, revision)) {
            let model = LaneModel::build(project, key.track, clip);
            let events = std::rc::Rc::new(model.events());
            *cached = Some(CachedModel {
                key: (key, revision),
                clip: std::rc::Rc::new(clip.clone()),
                model: std::rc::Rc::new(model),
                events,
            });
        }
        let cached = cached.as_ref().expect("model populated above");
        (cached.clip.clone(), cached.model.clone())
    }

    /// The event-only projection shares the same clip/revision cache as Overview.
    pub(crate) fn events(&self) -> std::rc::Rc<LaneModel> {
        self.0
            .borrow()
            .as_ref()
            .expect("get populates the model")
            .events
            .clone()
    }
}

impl LaneModel {
    pub(crate) fn build(project: &Project, track: TrackId, clip: &Clip) -> Self {
        let owner = project.track(track);
        let refs = clip.lane_refs();
        let mut rows = Vec::new();
        let mut top = 0.0;
        let mut push = |source: usize,
                        kind: RowKind,
                        (device, name): (String, String),
                        dangling: bool,
                        height: f32| {
            let holds_values = match &kind {
                RowKind::Event {
                    reference: HitRef::Event(reference),
                    ..
                } => owner
                    .and_then(|t| t.event(&project.definitions, reference))
                    .is_none_or(|(_, e)| matches!(e.values, HitValues::OnHit(_))),
                RowKind::Event { .. } | RowKind::Group(_) => false,
                RowKind::Envelope(_) => true,
            };
            rows.push(LaneRow {
                source,
                kind,
                device,
                name,
                holds_values,
                nested: None,
                dangling,
                top,
                height,
            });
            top += height;
        };
        let mut grouped = None;
        for (source, identity) in
            super::event_editor::lanes::displayed(&project.definitions, owner, clip)
                .into_iter()
                .enumerate()
        {
            match identity {
                super::event_editor::lanes::Identity::Event(reference)
                    if grouped == Some(reference.device) => {}
                super::event_editor::lanes::Identity::Event(reference) => {
                    if let Some(group) = owner.and_then(|t| group::of(t, &reference, clip)) {
                        grouped = Some(group.device);
                        let height = group.height();
                        push(
                            source,
                            RowKind::Group(std::rc::Rc::new(group)),
                            Default::default(),
                            false,
                            height,
                        );
                        continue;
                    }
                    let (device, name) = owner.map_or_else(Default::default, |t| {
                        (
                            t.event(&project.definitions, &reference)
                                .map(|(d, _)| d.name.clone())
                                .unwrap_or_default(),
                            t.event_label(&project.definitions, &reference).into_owned(),
                        )
                    });
                    push(
                        source,
                        RowKind::Event {
                            index: refs.iter().position(|r| *r == reference),
                            reference: HitRef::Event(reference),
                        },
                        (device, name),
                        false,
                        EVENT_LANE_HEIGHT,
                    );
                }
                super::event_editor::lanes::Identity::Message(key) => {
                    let message = clip
                        .lanes
                        .iter()
                        .filter_map(|l| l.message())
                        .find(|m| m.key == key)
                        .expect("displayed message lane belongs to clip");
                    let (address, arguments) = message_parts(message);
                    let dangling = owner
                        .is_some_and(|t| t.lane_dangles(&project.definitions, message).is_some());
                    push(
                        source,
                        RowKind::Event {
                            index: None,
                            reference: HitRef::Message(key),
                        },
                        (arguments, address),
                        dangling,
                        EVENT_LANE_HEIGHT,
                    );
                }
                super::event_editor::lanes::Identity::Envelope(target) => {
                    let envelope = clip
                        .lanes
                        .iter()
                        .filter_map(|l| l.envelope())
                        .find(|e| e.target == target)
                        .expect("displayed envelope belongs to clip");
                    let (device, name) = owner.map_or_else(Default::default, |t| {
                        lane_names(&project.definitions, t, &target)
                    });
                    push(
                        source,
                        RowKind::Envelope(std::rc::Rc::new(envelope_row(
                            &project.definitions,
                            owner,
                            track,
                            envelope,
                        ))),
                        (device, name),
                        false,
                        ENVELOPE_LANE_HEIGHT,
                    );
                }
            }
        }
        Self { rows }
    }

    /// Events keeps event and message identities and order, closing the gaps left by envelope
    /// rows.
    pub(crate) fn events(&self) -> Self {
        let mut top = 0.0;
        let rows = self
            .rows
            .iter()
            .filter(|r| matches!(r.kind, RowKind::Event { .. } | RowKind::Group(_)))
            .map(|r| {
                let mut row = r.clone();
                row.top = top;
                top += row.height;
                row
            })
            .collect();
        Self { rows }
    }

    /// A model of plain event lanes, for tests that need rows but no project.
    #[cfg(test)]
    pub(crate) fn of_events(references: &[qtable_engine::model::EventRef]) -> Self {
        Self {
            rows: references
                .iter()
                .enumerate()
                .map(|(index, reference)| LaneRow {
                    source: index,
                    kind: RowKind::Event {
                        index: Some(index),
                        reference: HitRef::Event(reference.clone()),
                    },
                    device: String::new(),
                    name: String::new(),
                    holds_values: true,
                    nested: None,
                    dangling: false,
                    top: index as f32 * EVENT_LANE_HEIGHT,
                    height: EVENT_LANE_HEIGHT,
                })
                .collect(),
        }
    }

    pub(crate) fn height(&self) -> f32 {
        self.rows.last().map_or(0.0, |r| r.top + r.height)
    }

    /// The row covering `y`, counted from the first lane's top.
    pub(crate) fn row_at(&self, y: f32) -> Option<usize> {
        if y < 0.0 {
            return None;
        }
        let row = self.rows.partition_point(|r| r.top + r.height <= y);
        (row < self.rows.len()).then_some(row)
    }

    /// The row of the event or message lane that plays `reference`: a Triggers row's group,
    /// even while it is open.
    pub(crate) fn event_row(&self, reference: &HitRef) -> Option<usize> {
        self.event_rows(reference).next()
    }

    /// Every row that draws `reference`'s hits: its lane, or its group and, while the group is
    /// open, its row's lane under it.
    pub(crate) fn event_rows<'a>(
        &'a self,
        reference: &'a HitRef,
    ) -> impl Iterator<Item = usize> + 'a {
        self.rows
            .iter()
            .enumerate()
            .filter(move |(_, r)| match &r.kind {
                RowKind::Event { reference: r, .. } => r == reference,
                RowKind::Group(g) => g.holds(reference),
                RowKind::Envelope(_) => false,
            })
            .map(|(row, _)| row)
    }

    /// Whether row `row` is a group shown open: its rows' lanes follow it.
    pub(crate) fn is_open(&self, row: usize) -> bool {
        let Some(group) = self.rows.get(row).and_then(|r| r.kind.group()) else {
            return false;
        };
        self.rows
            .get(row + 1)
            .and_then(|r| r.nested.as_ref())
            .is_some_and(|entry| entry.reference.device == group.device)
    }

    /// This model with each group that `open` names opened (decided 2026-12-16, approach 3 of
    /// the clip editor's mockups): the group stays where it is, and under it come lanes for
    /// every row of the list, in list order, each an ordinary event lane of its row. Every row,
    /// not only those the clip hits (changed 2026-12-21): an opened lane is where a row's first
    /// hit is drawn, so a clip with no hits yet must open too. The open state is the view's, so
    /// the cached model stays closed and this runs per view.
    pub(crate) fn opened(&self, clip: &Clip, open: impl Fn(DeviceId) -> bool) -> Self {
        let refs = clip.lane_refs();
        let mut rows = Vec::with_capacity(self.rows.len());
        let mut top = 0.0;
        for row in &self.rows {
            let mut shown = row.clone();
            shown.top = top;
            top += shown.height;
            let group = row.kind.group().filter(|g| open(g.device)).cloned();
            rows.push(shown);
            let Some(group) = group else {
                continue;
            };
            for entry in &group.entries {
                rows.push(LaneRow {
                    // The list's rows follow one another in the complete lane list.
                    source: row.source + entry.number - 1,
                    kind: RowKind::Event {
                        index: refs.iter().position(|r| *r == entry.reference),
                        reference: HitRef::Event(entry.reference.clone()),
                    },
                    device: group.name.clone(),
                    name: entry.display_name().to_owned(),
                    holds_values: false,
                    nested: Some(entry.clone()),
                    dangling: false,
                    top,
                    height: EVENT_LANE_HEIGHT,
                });
                top += EVENT_LANE_HEIGHT;
            }
        }
        Self { rows }
    }

    /// This model with each group's chips stacked for a view (`GroupRow::stacked`), each group
    /// as tall as its stacks, and the rows below it moved down to make room.
    pub(crate) fn stacked(
        &self,
        clip: &Clip,
        x: impl Fn(BeatTime) -> f32,
        width: impl Fn(&str) -> f32,
    ) -> Self {
        if !self.rows.iter().any(|r| r.kind.group().is_some()) {
            return self.clone();
        }
        let mut top = 0.0;
        let rows = self
            .rows
            .iter()
            .map(|r| {
                let mut row = r.clone();
                if let RowKind::Group(g) = &r.kind {
                    let group = g.stacked(clip, &x, &width);
                    row.height = group.height();
                    row.kind = RowKind::Group(std::rc::Rc::new(group));
                }
                row.top = top;
                top += row.height;
                row
            })
            .collect();
        Self { rows }
    }
}

/// A message lane's canonical text split as its header draws it: the address (with `abs` when
/// absolute) in text ink, and the arguments after it in parent ink. Both as `shown`.
pub(crate) fn message_parts(message: &qtable_engine::model::MessageLane) -> (String, String) {
    block_parts(&message.block)
}

/// A block split as a header draws it, compactly (decided 2026-12-21): its first line that
/// isn't a comment, split as `split_message` splits a message (a setter after what it sets, `surface.gain` then `+= 0.1`; a
/// comment whole, as the address), then the count of its other lines (`+2`) at the end of the arguments, in their ink.
pub(crate) fn block_parts(block: &qtable_engine::model::MessageBlock) -> (String, String) {
    use qtable_engine::model::MessageLine;
    let (address, arguments) = match block.lines.get(block.shown_at()) {
        Some(MessageLine::Message(m)) => split_message(
            &qtable_engine::model::message_text(&m.path, &m.arguments),
            &m.path,
        ),
        Some(MessageLine::Setter(setter)) => {
            let text = setter.text();
            // The read on its left, as typed, is its first expression.
            let target = setter
                .expressions()
                .next()
                .map_or(0, |target| target.text().trim().len());
            let (target, rest) = text.split_at(target);
            (
                shown(target).into_owned(),
                shown(rest.trim_start()).into_owned(),
            )
        }
        Some(line) => (crate::block_lines::line_text(line), String::new()),
        None => (String::new(), String::new()),
    };
    let more = crate::block_lines::more(block.lines.len().saturating_sub(1));
    let arguments = match (arguments.is_empty(), more.is_empty()) {
        (_, true) => arguments,
        (true, false) => more,
        (false, false) => format!("{arguments}  {more}"),
    };
    (address, arguments)
}

/// Message `text`, whose address is `path`, split as a message lane's header draws it
/// (`message_parts`): the address with `abs` when absolute, then the arguments.
pub(crate) fn split_message(text: &str, path: &MessagePath) -> (String, String) {
    let address = match path.address() {
        OscAddress::Relative(path) => path.len(),
        OscAddress::Absolute(path) => "abs ".len() + path.len(),
    };
    let (address, arguments) = text.split_at(address.min(text.len()));
    (
        shown(address).into_owned(),
        shown(arguments.trim_start()).into_owned(),
    )
}

/// How a message lane's header inks one run of its text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HeaderInk {
    /// The address's literal text.
    Text,
    /// The arguments, and an expression wherever it sits.
    Parent,
}

/// A message row's header as runs in their inks (design of 2026-12-15, "How it reads"): the
/// address in text ink, except an expression in it, which takes the dimmer parent ink the
/// arguments after it take. `address` and `arguments` are the row's `name` and `device`
/// (`message_parts`); the arguments' run starts with the space that separates them.
pub(crate) fn header_runs(address: &str, arguments: &str) -> Vec<(String, HeaderInk)> {
    let mut runs = Vec::new();
    let mut rest = address;
    // An address holds a brace only around an expression, or in the quoted name of a Surface that
    // one reads or a setter writes (`surface("a}b").gain`).
    let brace = |text: &str, brace: char| {
        crate::control::measure::unquoted(text)
            .find(|(_, c)| *c == brace)
            .map(|(at, _)| at)
    };
    while let Some(open) = brace(rest, '{') {
        let close = brace(&rest[open..], '}').map_or(rest.len(), |i| open + i + 1);
        if open > 0 {
            runs.push((rest[..open].to_owned(), HeaderInk::Text));
        }
        runs.push((rest[open..close].to_owned(), HeaderInk::Parent));
        rest = &rest[close..];
    }
    if !rest.is_empty() {
        runs.push((rest.to_owned(), HeaderInk::Text));
    }
    if !arguments.is_empty() {
        runs.push((format!(" {arguments}"), HeaderInk::Parent));
    }
    runs
}

/// A message lane's whole text as the Message field shows it: each line as `shown`, one per
/// line of its stack (`block_lines::text`).
pub(crate) fn message_text(message: &qtable_engine::model::MessageLane) -> String {
    crate::block_lines::text(&message.block)
}

/// Message text for one line of display: each control character (a String in a hand-edited set
/// may hold a newline or a tab) as its Unicode control picture, `␊` for a newline, so a header,
/// the Message field and the Info View stay one line and show that something is there.
pub(crate) fn shown(text: &str) -> std::borrow::Cow<'_, str> {
    if !text.chars().any(char::is_control) {
        return std::borrow::Cow::Borrowed(text);
    }
    text.chars()
        .map(|c| match c {
            '\u{0}'..='\u{1f}' => char::from_u32(0x2400 + c as u32).unwrap_or('\u{fffd}'),
            '\u{7f}' => '\u{2421}',
            c if c.is_control() => '\u{fffd}',
            c => c,
        })
        .collect::<String>()
        .into()
}

fn envelope_row(
    definitions: &qtable_engine::model::Definitions,
    owner: Option<&qtable_engine::model::Track>,
    track: TrackId,
    envelope: &qtable_engine::model::AutomationEnvelope,
) -> EnvelopeRow {
    // Everything about the argument comes from its device kind, through the seam.
    let info = owner.and_then(|t| t.argument_info(definitions, &envelope.target));
    let field = info.as_ref().map(|i| i.field());
    let row = Row {
        lane: owner
            .and_then(|t| t.lane_numbers(definitions, &envelope.target).ok())
            .unwrap_or_else(|| {
                LaneNumbers::new(None, [(envelope.target.clone(), own_number(field))])
            }),
        number: 0,
    };
    // A Threshold is in sent units after Mapping, the lane in the argument's own units, so a
    // parameter with a mapping gives the lane none (drawing then keeps its pixel tolerance).
    let threshold = |argument: &ArgumentRef| {
        owner
            .and_then(|t| t.argument_info(definitions, argument))
            .filter(|info| info.parameter.mapping.is_none())
            .map_or(0.0, |info| info.field().threshold)
    };
    let thresholds: Vec<_> = match &row.lane.colour {
        // Its arguments' thresholds are in their units, and not in the colour's.
        Some(_) => vec![0.0; row.lane.numbers.len()],
        None => row.lane.arguments.iter().map(threshold).collect(),
    };
    EnvelopeRow {
        field: envelope.target.on(track),
        target: envelope.target.clone(),
        axis: row.shown().axis,
        min: row.shown().spec.min,
        max: row.shown().spec.max,
        row,
        labels: field.map(|f| f.value_labels()).unwrap_or_default(),
        control: field.map(|f| f.control),
        points: envelope.points.clone(),
        threshold: thresholds[0],
        thresholds,
        region: envelope.region,
    }
}

/// The number of an argument no lane of its own can stand on, or of one its device no longer
/// answers for, which reads from 0 to 1.
fn own_number(field: Option<&FieldInfo<'_>>) -> LaneNumber {
    LaneNumber {
        axis: field.map_or(Axis::Continuous, |f| f.axis),
        spec: field.map_or_else(
            || ParameterSpec {
                name: "".into(),
                min: 0.0,
                max: 1.0,
                default: 0.0,
                kind: ParameterKind::Continuous,
                unit: Unit::None,
            },
            |f| f.spec.clone().into_owned(),
        ),
    }
}

/// The device and argument names as the seam gives them, so what a message says of an argument and
/// the remote descriptor read one name ("Position x").
pub(crate) fn argument_names(
    definitions: &qtable_engine::model::Definitions,
    track: &qtable_engine::model::Track,
    target: &ArgumentRef,
) -> (String, String) {
    track
        .argument_info(definitions, target)
        .map_or_else(Default::default, |info| {
            (info.device_name.to_string(), info.name())
        })
}

/// The device's name and the lane's, as its header and the chooser show them: its argument's, but
/// the one lane of a control that takes several goes by the parameter's name, with the arguments'
/// own where it doesn't take them all.
pub(crate) fn lane_names(
    definitions: &qtable_engine::model::Definitions,
    track: &qtable_engine::model::Track,
    target: &ArgumentRef,
) -> (String, String) {
    let whole = track.lane_numbers(definitions, target).ok();
    let whole = whole.filter(|lane| lane.kind.is_some());
    let (Some(lane), Some(info)) = (whole, track.argument_info(definitions, target)) else {
        return argument_names(definitions, track, target);
    };
    let fields = info.parameter.fields.iter();
    let fields = fields.filter(|field| field.variable.is_none());
    let (taken, rest): (Vec<_>, Vec<_>) =
        fields.partition(|field| lane.arguments.iter().any(|a| a.field == *field.key));
    let mut name = info.parameter.name.to_string();
    for field in taken.iter().filter(|_| !rest.is_empty()) {
        name.push(' ');
        name.push_str(&field.name);
    }
    (info.device_name.to_string(), name)
}

/// The area between two lines, each of `(ticks, value)`.
fn outline(top: Vec<(f64, f64)>, foot: Vec<(f64, f64)>, at: impl Fn(f64, f64) -> Point) -> Path {
    Path::new(|path| {
        let round = top.into_iter().chain(foot.into_iter().rev());
        for (index, (ticks, value)) in round.enumerate() {
            match index {
                0 => path.move_to(at(ticks, value)),
                _ => path.line_to(at(ticks, value)),
            }
        }
        path.close();
    })
}

impl EnvelopeRow {
    /// The row of an argument the clip has no lane for (yet): no points, same axis and range.
    pub(crate) fn of_argument(project: &Project, track: TrackId, target: &ArgumentRef) -> Self {
        envelope_row(
            &project.definitions,
            project.track(track),
            track,
            &qtable_engine::model::AutomationEnvelope {
                region: None,
                target: target.clone(),
                points: vec![],
            },
        )
    }

    /// `value` of the argument `target`, in its own control's form; a colour's lane shows its hue, and not
    /// what its first argument is sent.
    pub(crate) fn argument_text(
        project: &Project,
        track: TrackId,
        target: &ArgumentRef,
        value: f64,
    ) -> String {
        let mut row = Self::of_argument(project, track, target);
        if row.row.lane.colour.is_some() {
            let owner = project.track(track);
            let info = owner.and_then(|t| t.argument_info(&project.definitions, target));
            let number = own_number(info.as_ref().map(|info| info.field()));
            row.axis = number.axis;
            row.row.lane = LaneNumbers::new(None, [(target.clone(), number)]);
        }
        row.value_text(value)
    }

    /// This lane with another of its numbers shown.
    pub(crate) fn on(&self, number: usize) -> Self {
        let mut row = self.row.clone();
        row.number = number;
        Self {
            axis: row.shown().axis,
            min: row.shown().spec.min,
            max: row.shown().spec.max,
            threshold: self.thresholds[number],
            row,
            ..self.clone()
        }
    }

    /// The arguments the lane drives, in its numbers' order.
    pub(crate) fn fields(&self) -> impl Iterator<Item = FieldRef> + '_ {
        let track = self.field.parameter.track;
        self.row.lane.arguments.iter().map(move |a| a.on(track))
    }

    /// What its row shows live: its argument's value, overridden once any argument of its lane is, since
    /// the lane is drawn in one ink.
    pub(crate) fn live(
        &self,
        project: &Project,
        automation: &[qtable_engine::scheduler::AutomationValue],
    ) -> Option<Effective> {
        let mut live = live_value(project, automation, &self.field)?;
        let mut others = self
            .fields()
            .filter_map(|field| effective_in(automation, &field));
        if let Some(taken) = others.find(Effective::overridden) {
            live.state = taken.state;
        }
        Some(live)
    }

    /// `points`, each of the shown number alone, as a write to this row takes them.
    pub(crate) fn content(&self, points: Vec<Breakpoint>) -> qtable_engine::edit::LaneContent {
        use qtable_engine::edit::LaneContent;
        match self.row.lane.kind {
            Some(_) => LaneContent::Row {
                number: self.row.number,
                points,
            },
            None => LaneContent::Points(points),
        }
    }

    /// A value in the argument's control form: a number, an Enum label, or Off and On.
    pub(crate) fn value_text(&self, value: f64) -> String {
        if self.row.goes_round() {
            return format!("{value:.0}°");
        }
        match self.axis {
            Axis::Discrete => self
                .labels
                .get(value.round().max(0.0) as usize)
                .cloned()
                .unwrap_or_else(|| format_float(value, Some(2))),
            Axis::Stepped => format!("{}", value.round() as i64),
            Axis::Continuous => format_float(value, Some(2)),
        }
    }

    /// What a point of the lane holds, one number after the other.
    pub(crate) fn values_text(&self, values: &[f64]) -> String {
        let values = values.iter().take(self.row.lane.numbers.len()).enumerate();
        values
            .map(|(number, value)| self.on(number).value_text(*value))
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// This row as the gestures and every drawing see it: `Lane` is the one x/y mapper.
    pub(crate) fn lane(&self, plot: Plot, length: BeatTime, grid: u64) -> PointLane {
        PointLane::new(plot, (length, grid), self.row.clone(), &self.points)
    }

    /// The curve as `(ticks, value)` samples from the engine's own evaluation
    /// (`LaneReader`): one per `step` ticks, plus each breakpoint and the
    /// instant before it, so jumps and steps come out vertical. Stepped (Int) arguments draw
    /// as the unrounded line, as design section 2 says; only Discrete ones hold.
    pub(crate) fn samples(&self, length: BeatTime, step: f64) -> Vec<(f64, f64)> {
        self.samples_as(length, step, self.row.line_axis())
    }

    /// `samples` evaluated on `axis`: the one-lane view draws a Stepped argument's rounded
    /// staircase faintly behind its line by asking for `Axis::Stepped`.
    pub(crate) fn samples_as(&self, length: BeatTime, step: f64, axis: Axis) -> Vec<(f64, f64)> {
        self.samples_within((0.0, length.ticks() as f64), step, axis)
    }

    /// `samples_as` over the ticks `[window.0, window.1]` only: one sample every `step` ticks
    /// from the window's start, its two ends, and each breakpoint inside it with the instant
    /// before. A zoomed view asks for its visible window, so the work follows the pixels it
    /// draws, not the clip's length.
    pub(crate) fn samples_within(
        &self,
        window: (f64, f64),
        step: f64,
        axis: Axis,
    ) -> Vec<(f64, f64)> {
        let reader = self.row.reader(&self.points, axis);
        let (start, end) = window;
        let mut at = vec![start, end];
        let step = step.max(1.0);
        let mut tick = start + step;
        while tick < end {
            at.push(tick);
            tick += step;
        }
        for p in &self.points {
            let t = p.time.ticks() as f64;
            if t < start || t > end {
                continue;
            }
            at.push(t);
            if t > 0.0 {
                at.push(t - 0.001);
            }
        }
        at.sort_by(f64::total_cmp);
        at.dedup();
        at.into_iter()
            .filter_map(|t| Some((t, reader.read(&self.points, t)?[self.row.number])))
            .collect()
    }

    /// `points` as one polyline on `lane`, evaluated on `axis` (`None` for the line itself, as
    /// `samples` gives it; one sample a pixel, plus each
    /// breakpoint) and kept to `span` ticks. The one stroke every view of a curve shares, so a
    /// look change lands once.
    pub(crate) fn polyline(
        &self,
        points: &[Breakpoint],
        lane: &PointLane,
        axis: Option<Axis>,
        span: (f64, f64),
    ) -> Path {
        let per_pixel = lane.time.ticks_per_px();
        let shown = Self {
            points: points.to_vec(),
            ..self.clone()
        };
        // The line itself draws Stepped arguments unrounded (`samples`); a given axis is taken
        // as it comes.
        let axis = axis.unwrap_or_else(|| self.row.line_axis());
        let samples = shown.samples_within(lane.time.visible_range(), per_pixel, axis);
        let half = (self.max - self.min) / 2.0;
        let mut last: Option<(f64, f64)> = None;
        // Where a hue goes on past 360 the line leaves off and goes on from 0. A cut keeps its upright.
        let mut goes_on = |ticks: f64, value: f64| {
            let before = last.replace((ticks, value));
            let round = |(at, was): (f64, f64)| ticks - at > 0.01 && (value - was).abs() > half;
            !(self.row.goes_round() && before.is_some_and(round))
        };
        Path::new(|p| {
            let mut first = true;
            for (ticks, value) in samples
                .into_iter()
                .filter(|(ticks, _)| *ticks >= span.0 && *ticks <= span.1)
            {
                let at = Point::new(lane.x(BeatTime(ticks.round() as u64)), lane.y(value));
                let goes_on = goes_on(ticks, value);
                if first || !goes_on {
                    p.move_to(at);
                    first = false;
                } else {
                    p.line_to(at);
                }
            }
        })
    }

    /// The area between the lines of a span's two numbers through `points`, across the whole lane.
    pub(crate) fn band(&self, points: &[Breakpoint], lane: &PointLane) -> Path {
        let shown = Self {
            points: points.to_vec(),
            ..self.clone()
        };
        let (window, step) = (lane.time.visible_range(), lane.time.ticks_per_px());
        let line = |number: usize| {
            let row = shown.on(number);
            row.samples_within(window, step, row.row.line_axis())
        };
        outline(line(1), line(0), |ticks, value| {
            Point::new(lane.x(BeatTime(ticks.round() as u64)), lane.y(value))
        })
    }

    /// What each of the lane's numbers holds now, from what its arguments hold.
    pub(crate) fn held(
        &self,
        project: &Project,
        automation: &[qtable_engine::scheduler::AutomationValue],
    ) -> Vec<f64> {
        let live = |field| live_value(project, automation, &field);
        let values: Vec<_> = self.fields().filter_map(live).map(|l| l.value).collect();
        if values.len() < self.row.lane.arguments.len() {
            return Vec::new();
        }
        self.row.lane.numbers_of(&values, None)
    }
}

impl LaneModel {
    /// One entry per row: `None` for an event lane. An argument the engine isn't driving shows
    /// its stored value, following (a clip that isn't playing has overridden nothing).
    pub(crate) fn live(
        &self,
        project: &Project,
        automation: &[qtable_engine::scheduler::AutomationValue],
    ) -> Vec<Option<Effective>> {
        self.rows
            .iter()
            .map(|row| {
                let RowKind::Envelope(envelope) = &row.kind else {
                    return None;
                };
                envelope.live(project, automation)
            })
            .collect()
    }
}

impl LaneModel {
    /// What the numbers of each lane that has several hold now, by row; nothing for the others, whose
    /// one value `live` has.
    pub(crate) fn held(
        &self,
        project: &Project,
        automation: &[qtable_engine::scheduler::AutomationValue],
    ) -> Vec<Vec<f64>> {
        let held = |row: &LaneRow| match &row.kind {
            RowKind::Envelope(lane) if lane.row.lane.kind.is_some() => {
                lane.held(project, automation)
            }
            _ => Vec::new(),
        };
        self.rows.iter().map(held).collect()
    }
}

/// What an envelope header shows live: an argument's value as the engine reports it, else as
/// the project stores it, following (a clip that isn't playing has overridden nothing).
pub(crate) fn live_value(
    project: &Project,
    automation: &[qtable_engine::scheduler::AutomationValue],
    field: &FieldRef,
) -> Option<Effective> {
    effective_in(automation, field).or_else(|| {
        project.field(field).map(|f| Effective {
            value: f.value,
            state: AutomationState::None,
        })
    })
}

pub(crate) mod group;
mod region;

pub(crate) use group::{GroupEntry, GroupRow};

#[cfg(test)]
pub(crate) mod tests;
