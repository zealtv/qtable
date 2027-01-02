//! What an address carries behind the Remaps on its way out, where a strip's meter reads it: the range
//! each number was declared to have, taken through them.
//!
//! Each message the source may send walks past the Remaps as the engine would have it
//! (`qtable_engine::remap`), with a mark in place of each number, so what is picked, where it goes and what
//! leaves alone are the engine's own answers. The one that arrives at the address the meter shows says what
//! the address carries. Out ranges count as they were typed (`RemapRow::out_span`), whatever moves a bound.
//!
//! **Never a wrong range.** Where two answers fit (a lane turns a Remap on and off, two Outputs' chains
//! differ, two numbers go to one address), or none can be found, there is none.
use super::{
    Kind, Range, Says, by_types, of_event_fields, of_fields, point_output, point_range, range_of,
    says,
};
use qtable_engine::meter::Band;
use qtable_engine::model::{
    Control, DEVICE_ON, Device, DeviceId, DeviceKind, EntryKey, FieldDef, FieldType, JointControl,
    JointKind, MessageArgument, MessageBlock, OscAddress, ParameterKey, ParticleForm,
    ParticleOutput, PathLevel, PathValue, PathValues, PathVariable, Project, RemapDevice,
    RemapOutside, RemapRow, SurfaceView, TrackId, VariableValues, resolve_address,
};
use qtable_engine::remap::{Now, Remapper, stored};
use qtable_engine::sent::{OscMessage, OscType};
use qtable_engine::source::{KeyId, Source};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// The most addresses followed at once for one message: more (two long variables, say) and nothing is said
/// of the range.
const MOST: usize = 64;

/// The most arguments a stream's message is followed for: every one a row can name.
const STREAMED: usize = u8::MAX as usize;

/// One Remap on the way.
struct Stage<'a> {
    device: &'a RemapDevice,
    remapper: Remapper,
    /// Whether it may act, and whether it may be off.
    on: bool,
    off: bool,
    /// The rows with a lane on one of their numbers, by argument.
    moved: Vec<u8>,
}

impl<'a> Stage<'a> {
    fn of(project: &Project, device: &'a Device) -> Option<Self> {
        let DeviceKind::Remap(remap) = &device.kind else {
            return None;
        };
        let (track, _) = project.device(device.id)?;
        let lanes = |key: &ParameterKey| track.has_lane(device.id, key);
        let switched = lanes(&ParameterKey(DEVICE_ON.into()));
        let rows = remap.rows.iter();
        let moved = rows.filter(|row| lanes(&row.parameter_key()));
        Some(Self {
            device: remap,
            remapper: Remapper::of(remap)?,
            on: device.active || switched,
            off: !device.active || switched,
            moved: moved.map(|row| row.argument).collect(),
        })
        .filter(|stage| stage.on)
    }

    fn moves_addresses(&self) -> bool {
        let mut rows = self.device.rows.iter();
        !self.device.send_as.is_empty() || rows.any(|row| !row.address.is_empty())
    }

    /// What `messages` leave as, in each way they may; what several of them become is followed once. None
    /// where there are too many. `sent` is where they arrive in the end, if no Send As comes after this.
    fn pass(&self, messages: Vec<Walked>, sent: Option<&str>) -> Option<Vec<Walked>> {
        // From here an address only grows, so one that `sent` doesn't begin with leads elsewhere.
        let leads = |address: &str| {
            let begun = address.trim_end_matches('/');
            sent.is_none_or(|sent| sent.starts_with(begun))
        };
        let mut out = Vec::new();
        let mut taken: Vec<[Rc<[Argument]>; 2]> = Vec::new();
        let mut whole: Vec<Walked> = Vec::new();
        for message in messages {
            let picked = self.remapper.picks(&message.address);
            if (self.off || !picked) && leads(&message.address) {
                out.push(message.clone());
            }
            if picked {
                let held = |[was, _]: &&[Rc<[Argument]>; 2]| Rc::ptr_eq(was, &message.arguments);
                let arguments = taken.iter().find(held).map(|[_, is]| Rc::clone(is));
                let arguments = arguments.unwrap_or_else(|| {
                    let is = self.take(&message.arguments);
                    taken.push([message.arguments, Rc::clone(&is)]);
                    is
                });
                for address in self.addresses(&message.address, sent)? {
                    let same = |held: &Walked| {
                        held.address == address && Rc::ptr_eq(&held.arguments, &arguments)
                    };
                    if leads(&address) && !whole.iter().any(same) {
                        let arguments = Rc::clone(&arguments);
                        whole.push(Walked { address, arguments });
                    }
                }
            }
            if out.len() + whole.len() > MOST {
                return None;
            }
        }
        out.extend(whole.into_iter().flat_map(|whole| self.split(whole)));
        Some(out)
    }

    /// The arguments as its rows leave them.
    fn take(&self, arguments: &[Argument]) -> Rc<[Argument]> {
        let mut arguments = arguments.to_vec();
        for row in &self.device.rows {
            let argument = arguments.get_mut(usize::from(row.argument) - 1);
            if let Some(argument) = argument.filter(|argument| argument.number) {
                argument.take(row, self.device.outside, self.moved.contains(&row.argument));
            }
        }
        arguments.into()
    }

    /// The message with what its rows send to addresses of their own apart.
    fn split(&self, whole: Walked) -> Vec<Walked> {
        let args = (0..).zip(whole.arguments.iter());
        let marked = OscMessage {
            addr: whole.address,
            args: args.map(|(n, argument)| argument.mark(n)).collect(),
        };
        let mut parts = Vec::new();
        self.remapper.split(marked, &mut parts);
        let walked = parts.into_iter().map(|part| {
            let places = part.args.iter().filter_map(unmark);
            Walked {
                address: part.addr,
                arguments: places.map(|n| whole.arguments[n].clone()).collect(),
            }
        });
        walked.collect()
    }

    /// Where a message to `address`, which it picks, may go: one place, or one for each value of the
    /// variable in Send As: only those `sent` could begin with, where that is given. None where there are too
    /// many.
    fn addresses(&self, address: &str, sent: Option<&str>) -> Option<Vec<String>> {
        let leaves = |step| {
            let mut message = OscMessage {
                addr: address.to_owned(),
                args: Vec::new(),
            };
            self.remapper.change(&mut message, &mut At(step));
            message.addr
        };
        let Some(variable) = &self.device.variable else {
            return Some(vec![leaves(0)]);
        };
        let values = &variable.values;
        let step = |value| Some(values.quantised_step(values.number(&value)?));
        if let Some(sent) = sent {
            // The value stands where the braces do, and holds no slash.
            let lead = self.device.send_as.split('{').next().unwrap_or_default();
            let part = sent
                .strip_prefix(lead)
                .and_then(|rest| rest.split('/').next());
            let part = part.unwrap_or_default();
            let texts = part
                .char_indices()
                .map(|(at, c)| &part[..at + c.len_utf8()]);
            let steps = texts.filter_map(|text| step(values.value_of(text)?));
            return Some(steps.map(leaves).collect());
        }
        let steps = values.iter().filter_map(step);
        (values.len() <= MOST as u64).then(|| steps.map(leaves).collect())
    }
}

/// Send As's variable at one step.
struct At(u32);

impl Now for At {
    fn row(&mut self, _: &RemapRow) -> Option<[f64; 3]> {
        // It is asked for addresses alone.
        None
    }
    fn step(&mut self, _: &PathVariable) -> u32 {
        self.0
    }
}

/// A message on its way.
#[derive(Clone, Debug)]
struct Walked {
    address: String,
    arguments: Rc<[Argument]>,
}

#[derive(Clone, Debug)]
struct Argument {
    /// Its place in the message as it was sent.
    from: usize,
    number: bool,
    range: Option<[f64; 2]>,
    /// Whether a row has taken it.
    taken: bool,
    /// What a 1 that was sent is by now, while a 0 is still 0: what a toggle's on is.
    on: Option<f64>,
}

impl Argument {
    fn new(from: usize, number: bool, range: Option<[f64; 2]>) -> Self {
        Self {
            from,
            number,
            range,
            taken: false,
            on: Some(1.0),
        }
    }

    fn take(&mut self, row: &RemapRow, outside: RemapOutside, moved: bool) {
        if row.open && !moved {
            // It passes as it came.
            return;
        }
        let sends = |value| row.sends(value, outside, stored(row));
        self.on = self.on.filter(|_| !moved && sends(0.0) == 0.0);
        self.on = self.on.map(sends).filter(|on| *on != 0.0);
        self.range = leaves_in(row, outside, self.range);
        self.taken = true;
    }

    /// A number where it is one, and else what no row takes; `unmark` tells which argument it was.
    fn mark(&self, n: i32) -> OscType {
        if self.number {
            OscType::Int(n)
        } else {
            OscType::Long(i64::from(n))
        }
    }
}

fn unmark(mark: &OscType) -> Option<usize> {
    match *mark {
        OscType::Int(n) => usize::try_from(n).ok(),
        OscType::Long(n) => usize::try_from(n).ok(),
        _ => None,
    }
}

/// The range a number in `range` leaves `row` in. On Clamp that is the Out range whatever comes; on Extend
/// a number past the In range goes as far past the Out range.
fn leaves_in(row: &RemapRow, outside: RemapOutside, range: Option<[f64; 2]>) -> Option<[f64; 2]> {
    let span = row.out_span();
    if outside == RemapOutside::Clamp {
        return Some(span);
    }
    let [start, end] = row.typed_output();
    let ends = range?.map(|value| row.sends(value, outside, [start, end, row.curve]));
    Some([
        span[0].min(ends[0]).min(ends[1]),
        span[1].max(ends[0]).max(ends[1]),
    ])
}

/// The Remaps a message passes, in order.
struct Way<'a> {
    stages: Vec<Stage<'a>>,
    /// Whether one of them sends anything to another address.
    moves: bool,
    /// The last of them with a Send As. Past it an address only grows, by a row's Address.
    renames: Option<usize>,
}

impl<'a> Way<'a> {
    fn of(project: &'a Project, source: Source, output: TrackId) -> Self {
        let way = project.way_out(source.track(), source.device(), output);
        let stages = way.into_iter();
        let stages: Vec<_> = stages
            .filter_map(|device| Stage::of(project, device))
            .collect();
        Self {
            moves: stages.iter().any(Stage::moves_addresses),
            renames: stages
                .iter()
                .rposition(|stage| !stage.device.send_as.is_empty()),
            stages,
        }
    }
}

/// A strip, and the track of what it shows.
type StripAndSource = (TrackId, Option<TrackId>);
/// Where a way out starts, a track and its device, and the Output it leaves by.
type SourceAndOutput = (Option<TrackId>, Option<DeviceId>, TrackId);

/// Every way out that has been asked for, each read once for one state of the project: the rows of a
/// strip share a few.
#[derive(Default)]
pub(super) struct Ways<'a> {
    outputs: RefCell<HashMap<StripAndSource, Rc<[TrackId]>>>,
    ways: RefCell<HashMap<SourceAndOutput, Rc<Way<'a>>>>,
}

impl<'a> Ways<'a> {
    fn outputs(&self, project: &Project, strip: TrackId, source: Source) -> Rc<[TrackId]> {
        let mut held = self.outputs.borrow_mut();
        let held = held.entry((strip, source.track()));
        Rc::clone(held.or_insert_with(|| outputs(project, strip, source).into()))
    }

    fn way(&self, project: &'a Project, source: Source, output: TrackId) -> Rc<Way<'a>> {
        let mut held = self.ways.borrow_mut();
        let held = held.entry((source.track(), source.device(), output));
        Rc::clone(held.or_insert_with(|| Rc::new(Way::of(project, source, output))))
    }
}

/// What the address of `band` carries where the meter of `strip` reads it. None where no Remap stands on
/// the way, so it carries what was sent.
pub(super) fn behind_remaps<'a>(
    project: &'a Project,
    ways: &Ways<'a>,
    strip: TrackId,
    band: &Band,
) -> Option<Kind> {
    let outputs = ways.outputs(project, strip, band.source);
    let by = |output: &TrackId| (*output, ways.way(project, band.source, *output));
    let by: Vec<_> = outputs.iter().map(by).collect();
    if by.iter().all(|(_, way)| way.stages.is_empty()) {
        return None;
    }
    let found = by
        .iter()
        .map(|(output, way)| arrivals(project, *output, way, band));
    let found: Option<Vec<_>> = found.collect();
    let mut found = found.into_iter().flatten().flatten();
    let one = found
        .next()
        .filter(|first| found.all(|kind| kind == *first));
    Some(one.unwrap_or_else(|| undeclared(band)))
}

fn undeclared(band: &Band) -> Kind {
    by_types(band.kind, &band.last_args, &|_| None)
}

/// The Outputs by which a message of `source` reaches the meter of `strip`: an Output's own meter reads
/// what went there, any other what went everywhere.
fn outputs(project: &Project, strip: TrackId, source: Source) -> Vec<TrackId> {
    let is_output = |id| {
        let track = project.track(id);
        track.is_some_and(|track| track.capabilities().destination)
    };
    if is_output(strip) {
        return vec![strip];
    }
    let Some(track) = source.track() else {
        return Vec::new();
    };
    let all = project.path_destinations(track);
    let open: Vec<_> = all.iter().filter(|o| o.accepts_sends()).collect();
    if open.is_empty() {
        all.iter().map(|output| output.id).collect()
    } else {
        open.into_iter().map(|output| output.id).collect()
    }
}

/// What each message of the band's source that arrives at the band's address by `output` carries. None
/// where they can't all be followed.
fn arrivals(project: &Project, output: TrackId, way: &Way, band: &Band) -> Option<Vec<Kind>> {
    let origins = if way.moves {
        // Where no Send As changes what stands in front, that is still to be read in the band's address.
        let read = way.renames.is_none().then_some(&*band.address);
        sent_to(project, output, band.source, read)?
    } else {
        // No Remap changes the address, so what arrived there left for there.
        vec![at_its_address(project, band)]
    };
    let mut kinds = Vec::new();
    for (says, mut messages) in origins {
        for (n, stage) in way.stages.iter().enumerate() {
            let sent = (way.renames <= Some(n)).then_some(&*band.address);
            messages = stage.pass(messages, sent)?;
        }
        let arrived = messages.iter().filter(|message| message.fits(band));
        kinds.extend(arrived.map(|message| message.kind(&says, band)));
    }
    Some(kinds)
}

impl Walked {
    /// Whether it may be the band's latest message, by its address and its types.
    fn fits(&self, band: &Band) -> bool {
        let types = band.last_args.types();
        let count = self.arguments.len();
        // A stream's frame carries as many points as there are, and a bang may say that it is one.
        let any_count = count == 0 || self.arguments[count - 1].from + 1 >= STREAMED;
        *self.address == *band.address
            && (any_count || count == band.last_args.total())
            && self
                .arguments
                .iter()
                .zip(types)
                .all(|(argument, letter)| argument.number == b"if".contains(letter))
    }

    fn kind(&self, says: &Says, band: &Band) -> Kind {
        let declared = match says {
            Says::Parameter(parameter) => of_fields(&self.fields(&parameter.fields)),
            Says::Event(event) => Some(of_event_fields(&self.fields(&event.fields))),
            Says::Nothing => {
                let range = |n: usize| self.arguments.get(n)?.range.and_then(Range::of);
                Some(by_types(band.kind, &band.last_args, &range))
            }
        };
        declared.unwrap_or_else(|| undeclared(band))
    }

    /// Its arguments as a Surface would declare them that sent them as they are by now. `sent` is what the
    /// Surface that did send them declares.
    fn fields(&self, sent: &[FieldDef]) -> Vec<FieldDef> {
        let kept = || self.arguments.iter().filter(|a| a.from < sent.len());
        let controls = kept().filter(|a| sent[a.from].has_control()).count();
        let ranges = |at: std::ops::Range<usize>| {
            let mut taken = kept().filter(|a| at.contains(&a.from));
            let first = taken.next().map(|a| a.range);
            taken.all(|a| Some(a.range) == first)
        };
        let whole = |first: usize, joint: &JointControl| {
            let at = joint.positions(first);
            kept().filter(|a| at.contains(&a.from)).count() == at.len()
                // A span has one range for its two ends.
                && (joint.kind != JointKind::Span || ranges(at))
        };
        let fields = kept().map(|argument| {
            let mut field = sent[argument.from].clone();
            let joint = field.joint.take();
            field.joint = joint.filter(|joint| whole(argument.from, joint));
            // Alone, a toggle whose off is still 0 is still on or off.
            let switch = field.control == Control::Toggle && controls == 1;
            if argument.taken && !(switch && argument.on.is_some()) {
                field.control = Control::NumberBox;
                field.range = argument.range;
            }
            field
        });
        fields.collect()
    }
}

// ---- what the source may have sent ----

/// What says what a message carries, and the messages it is sent as: one to each address it may go to.
type Origin<'a> = (Says<'a>, Vec<Walked>);

/// The band's message, sent to the address it arrived at.
fn at_its_address<'a>(project: &'a Project, band: &Band) -> Origin<'a> {
    let says = says(project, band.source, &band.address);
    let arguments = match &says {
        Says::Parameter(parameter) => declared(&parameter.fields),
        Says::Event(event) => declared(&event.fields),
        Says::Nothing => {
            let types = band.last_args.types().iter().enumerate();
            types
                .map(|(n, letter)| {
                    let range = point_range(project, band.source, n);
                    Argument::new(n, b"if".contains(letter), range)
                })
                .collect()
        }
    };
    let address = band.address.to_string();
    (says, vec![Walked { address, arguments }])
}

fn declared(fields: &[FieldDef]) -> Rc<[Argument]> {
    let fields = fields.iter().enumerate();
    fields
        .map(|(n, field)| {
            let number =
                !field.is_colour() && matches!(field.value_type, FieldType::Float | FieldType::Int);
            let range = range_of(field).filter(|_| number && field.has_control());
            let range = range.map(|range| [range.low, range.high].map(f64::from));
            Argument::new(n, number, range)
        })
        .collect()
}

/// Every message `source` may send by `output`, at every value of the variables in its address, or only at
/// those `read` holds, where that is given. None where that can't be said: a path drawn anew at each send, a
/// source that has gone.
fn sent_to<'a>(
    project: &'a Project,
    output: TrackId,
    source: Source,
    read: Option<&str>,
) -> Option<Vec<Origin<'a>>> {
    let track = source.track()?;
    let all = pieces(project, track, source, read)?;
    let namespace = project.inherited_path(track, output, PathLevel::Under)?;
    let sent = |(says, pieces, arguments): Piece<'a>| {
        let sent = pieces.iter().map(|piece| Walked {
            address: resolve_address(&namespace, piece),
            arguments: Rc::clone(&arguments),
        });
        (says, sent.collect())
    };
    Some(all.into_iter().map(sent).collect())
}

/// What says what a message carries, the pieces its address may be, and its arguments.
type Piece<'a> = (Says<'a>, Vec<OscAddress>, Rc<[Argument]>);

fn pieces<'a>(
    project: &'a Project,
    track: TrackId,
    source: Source,
    read: Option<&str>,
) -> Option<Vec<Piece<'a>>> {
    let key = match source {
        Source::Generator { .. } => return streamed(project, source),
        Source::Script { .. } | Source::Output(_) => return None,
        Source::Parameter { key, .. } | Source::Control { key, .. } => Some(key),
        Source::Clip { .. } => None,
    };
    let track = project.track(track)?;
    let Some(id) = source.device() else {
        let Source::Clip { clip, .. } = source else {
            return None;
        };
        let slots = track.slots.iter();
        let mut clips = slots.filter_map(|slot| slot.clip.as_ref());
        let lanes = &clips.find(|c| c.id == clip)?.lanes;
        let blocks = lanes.iter().filter_map(|lane| lane.message());
        return plain(blocks.map(|lane| &lane.block));
    };
    let is_it = |entry: &EntryKey| key.is_none_or(|key| KeyId::of(&entry.0) == key);
    let Some(view) = track.surface_view(&project.definitions, id) else {
        let triggers = track.device(id)?.triggers()?;
        let rows = triggers.entries.iter().filter(|row| is_it(&row.key));
        let mut all = plain(rows.map(|row| &row.block))?;
        for piece in all.iter_mut().flat_map(|(_, pieces, _)| pieces) {
            if let OscAddress::Relative(_) = piece {
                *piece = OscAddress::Relative(resolve_address(triggers.path.as_str(), piece));
            }
        }
        return Some(all);
    };
    let variables = track.device(id)?.path_variables();
    if let Source::Parameter { key, .. } = source {
        let mut parameters = view.parameters().iter();
        let parameter = parameters.find(|p| KeyId::of(&p.key.0) == key)?;
        let at = every_piece(&view, variables, &parameter.path, read)?;
        let arguments = declared(&parameter.fields);
        return Some(vec![(Says::Parameter(parameter), at, arguments)]);
    }
    let events = view.events().iter().filter(|event| is_it(&event.key));
    events
        .map(|event| {
            let at = every_piece(&view, variables, &event.path, read)?;
            Some((Says::Event(event), at, declared(&event.fields)))
        })
        .collect()
}

/// `path` under the Surface's own, at every value of the variables placed there, or at those `read` holds.
/// None where there are too many.
fn every_piece(
    view: &SurfaceView,
    variables: &[PathVariable],
    path: &OscAddress,
    read: Option<&str>,
) -> Option<Vec<OscAddress>> {
    let mut pins = vec![PathValues::new()];
    if matches!(path, OscAddress::Relative(_)) {
        let placed = |variable: &&PathVariable| {
            let braces = format!("{{{}}}", variable.name);
            view.path().as_str().contains(&braces)
        };
        for variable in variables.iter().filter(placed) {
            let values = match read {
                Some(address) => values_in(&variable.values, address),
                None if variable.values.len() > MOST as u64 => return None,
                None => variable.values.iter().collect(),
            };
            if values.len() * pins.len() > MOST {
                return None;
            }
            let mut all = Vec::with_capacity(values.len() * pins.len());
            for value in &values {
                all.extend(pins.iter().cloned().map(|mut pins| {
                    pins.insert(variable.key.clone(), value.clone());
                    pins
                }));
            }
            pins = all;
        }
    }
    let pieces = pins.iter().map(|pins| view.piece_for(path, pins));
    Some(pieces.collect())
}

/// The values whose text stands somewhere in `address`.
fn values_in(values: &VariableValues, address: &str) -> Vec<PathValue> {
    let mut found = Vec::new();
    let runs = address.split(|c: char| !c.is_ascii_digit());
    for run in runs {
        let pieces = (0..run.len()).flat_map(|from| (from + 1..=run.len()).map(move |to| from..to));
        for piece in pieces {
            let value = values.value_of(&run[piece]);
            found.extend(value.filter(|value| !found.contains(value)));
        }
    }
    // A lone range has numbers alone, and may have a great many.
    if values.is_listed() {
        let names = values.iter().filter(|value| match value {
            PathValue::String(name) => address.contains(name.as_str()),
            PathValue::Int(_) => false,
        });
        for name in names {
            if !found.contains(&name) {
                found.push(name);
            }
        }
    }
    found
}

/// The messages of `blocks`. None where one's address is drawn anew at each send.
fn plain<'a>(blocks: impl IntoIterator<Item = &'a MessageBlock>) -> Option<Vec<Piece<'a>>> {
    let lines = blocks.into_iter().flat_map(MessageBlock::messages);
    lines
        .map(|(_, message)| {
            let arguments = message.arguments.iter().enumerate().map(|(n, argument)| {
                let number = matches!(
                    argument,
                    MessageArgument::Int(_) | MessageArgument::Float(_) | MessageArgument::Expr(_)
                );
                Argument::new(n, number, None)
            });
            let piece = message.path.is_constant().then(|| message.path.address());
            Some((Says::Nothing, vec![piece?.clone()], arguments.collect()))
        })
        .collect()
}

/// The message of a Particles device's output.
fn streamed(project: &Project, source: Source) -> Option<Vec<Piece<'_>>> {
    let (settings, output) = point_output(project, source)?;
    let template = settings.template(output)?;
    let numbers = template
        .arguments
        .iter()
        .map(|argument| matches!(argument.value_type(), FieldType::Float | FieldType::Int));
    let numbers: Vec<bool> = match (output, settings.form) {
        // A count, then every point's arguments in turn.
        (ParticleOutput::Update, ParticleForm::Frame) => {
            let points = numbers.cycle();
            std::iter::once(true).chain(points).take(STREAMED).collect()
        }
        _ => numbers.collect(),
    };
    let arguments = numbers.into_iter().enumerate();
    let arguments =
        arguments.map(|(n, number)| Argument::new(n, number, point_range(project, source, n)));
    Some(vec![(
        Says::Nothing,
        vec![template.address.clone()],
        arguments.collect(),
    )])
}
