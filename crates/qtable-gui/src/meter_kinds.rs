//! What an address carries, for a meter that draws each kind in its own way: a slider's number, a
//! pad's two, a colour, a word, a hit. One pure function, `kind_of`, reads it from the project and
//! what the meter feed keeps of the address's latest message (`Band`: its source and its type tag).
//!
//! - **A Surface says.** The source leads to the parameter or event of the Surface that sent the
//!   message, and that to its arguments' controls and ranges.
//! - **Where nothing says** (a clip's own message, a Triggers row, a generator's stream, an Output's
//!   own send, a source that has gone), the OSC types of the message do: numbers are numbers, a lone
//!   `T` or `F` is a switch, text is a word and an OSC colour a colour.
//! - **Never guessed** (decided 2026-12-29). Two numbers nothing declares are two numbers, not a pad;
//!   three are three numbers, not a colour; text that reads `#FF8800` is a word. Such text is a
//!   colour only where a Surface sends its colour as text.
//!
//! An address fed by two sources has the kind of the one that sent last, as the feed keeps that one.
//! A flood (told by its rate) and "other" (told by its row) are not kinds of an address.
use qtable_engine::meter::{Arg, Band, LastArgs, NUMBERS};
use qtable_engine::model::{
    ColourModel, Control, EntryKey, EnumOption, EventDef, FieldDef, FieldType, HitRef,
    JointControl, JointKind, OscAddress, OscArgument, ParameterDef, PathValues, Project,
    SurfaceView, TrackId,
};
use qtable_engine::sent::MessageKind;
use qtable_engine::source::{KeyId, Source};

/// The lowest and highest a number is declared to go.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Range {
    pub low: f32,
    pub high: f32,
}

impl Range {
    /// What a flag goes between, and a colour's channel at rest.
    const UNIT: Self = Self {
        low: 0.0,
        high: 1.0,
    };
    /// A channel of a colour sent in one argument, as the feed keeps it.
    const BYTE: Self = Self {
        low: 0.0,
        high: 255.0,
    };

    fn of([low, high]: [f64; 2]) -> Option<Self> {
        (low < high).then_some(Self {
            low: low as f32,
            high: high as f32,
        })
    }
}

/// The ranges of the numbers a mark carries, in its order: None for one nothing declares.
pub(crate) type Ranges = [Option<Range>; NUMBERS];

/// What an address carries. `at` is the place, among the numbers a mark carries
/// (`qtable_engine::meter::Numbers`), of the first that belongs to it: an argument before it may
/// send a path variable's value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Kind {
    /// Three numbers that make a colour, each with its range.
    Colour {
        at: usize,
        model: ColourModel,
        ranges: [Range; 3],
    },
    /// One number: a slider's, a dial's, a number box's.
    Number { at: usize, range: Option<Range> },
    /// A low and a high value on one range.
    Span { at: usize, range: Range },
    /// Several numbers, `count` of them carried.
    Numbers { count: usize, ranges: Ranges },
    /// An X and a Y.
    Pad { at: usize, ranges: [Range; 2] },
    /// On, or off: a number that is 0 when off.
    Switch { at: usize },
    /// Text.
    Word,
    /// An event, with the numbers it carried, if any.
    Hit { ranges: Ranges },
}

/// What `band`'s address carries, by its latest message.
pub(crate) fn kind_of(project: &Project, band: &Band) -> Kind {
    declared(project, band).unwrap_or_else(|| by_types(band.kind, &band.last_args))
}

// ---- what a Surface says ----

fn declared(project: &Project, band: &Band) -> Option<Kind> {
    match band.source {
        Source::Parameter { key, .. } => {
            let view = surface(project, band.source)?;
            let parameter = view
                .parameters()
                .iter()
                .find(|p| KeyId::of(&p.key.0) == key)?;
            of_parameter(parameter)
        }
        Source::Control { key, .. } => {
            let view = surface(project, band.source)?;
            let event = view.events().iter().find(|e| KeyId::of(&e.key.0) == key)?;
            Some(of_event(event))
        }
        Source::Clip { track, .. } => {
            let view = surface(project, band.source)?;
            hit_event(project, track, &view, band).map(of_event)
        }
        Source::Generator { .. } | Source::Output(_) => None,
    }
}

/// The Surface on the source's track that sent it.
fn surface(project: &Project, source: Source) -> Option<SurfaceView<'_>> {
    project
        .track(source.track()?)?
        .surface_view(&project.definitions, source.device()?)
}

/// The event a clip's hit played. The source names the clip and the device but not the event, so
/// the address tells them apart: the one the event sends to with the Surface's path variables, or
/// with those a hit pins. A variable an envelope moves gives an address the project doesn't hold;
/// then the event's own path at the end of the address does, if one event's alone fits.
fn hit_event<'a>(
    project: &Project,
    track: TrackId,
    view: &SurfaceView<'a>,
    band: &Band,
) -> Option<&'a EventDef> {
    if let [only] = view.events() {
        return Some(only);
    }
    let destinations = project.path_destinations(track);
    let sends_to = |piece: OscAddress| {
        destinations.iter().any(|destination| {
            project
                .resolve_event_address(track, destination.id, &piece)
                .is_some_and(|address| *address == *band.address)
        })
    };
    let pinned = pins(project, track, view, band.source);
    let exact = view.events().iter().find(|event| {
        sends_to(view.piece(&event.path))
            || pinned.iter().any(|(key, pins)| {
                **key == event.key && sends_to(view.piece_for(&event.path, pins))
            })
    });
    exact.or_else(|| {
        let mut ends = view.events().iter().filter(|event| match &event.path {
            OscAddress::Absolute(path) => **path == *band.address,
            OscAddress::Relative(path) => band
                .address
                .strip_suffix(path.trim_start_matches('/'))
                .is_some_and(|rest| rest.ends_with('/')),
        });
        ends.next().filter(|_| ends.next().is_none())
    })
}

/// The path variables the clip's hits on this Surface pin, and the event each plays.
fn pins<'a>(
    project: &'a Project,
    track: TrackId,
    view: &SurfaceView<'_>,
    source: Source,
) -> Vec<(&'a EntryKey, &'a PathValues)> {
    let Source::Clip { clip, .. } = source else {
        return Vec::new();
    };
    let Some(track) = project.track(track) else {
        return Vec::new();
    };
    let clip = track
        .slots
        .iter()
        .filter_map(|slot| slot.clip.as_ref())
        .find(|c| c.id == clip);
    clip.into_iter()
        .flat_map(|clip| &clip.events)
        .filter_map(|hit| match &hit.definition {
            HitRef::Event(event) if event.device == view.id() && !hit.variables.is_empty() => {
                Some((&event.key, &hit.variables))
            }
            _ => None,
        })
        .collect()
}

/// How many of a mark's numbers one argument takes: the feed passes text over, and reads a colour
/// as its four parts.
fn numbers_in(field: &FieldDef) -> usize {
    if field.is_colour() {
        return 4;
    }
    match field.value_type {
        FieldType::Float | FieldType::Int | FieldType::Bool => 1,
        FieldType::Colour => 4,
        FieldType::String => 0,
    }
}

/// The range an argument's number is declared to keep to.
fn range_of(field: &FieldDef) -> Option<Range> {
    match field.control {
        Control::Slider | Control::Dial | Control::NumberBox => field.range.and_then(Range::of),
        Control::Toggle => Some(Range::UNIT),
        Control::Enum => options_range(&field.options),
        Control::Text => (field.value_type == FieldType::Bool).then_some(Range::UNIT),
        Control::Colour => Some(Range::BYTE),
    }
}

/// From the least to the greatest number an Enum offers.
fn options_range(options: &[EnumOption]) -> Option<Range> {
    let numbers = options.iter().filter_map(|option| match option.value {
        OscArgument::Float(v) => Some(f64::from(v)),
        OscArgument::Int(v) => Some(f64::from(v)),
        OscArgument::Bool(v) => Some(f64::from(v)),
        OscArgument::String(_) | OscArgument::Colour(_) => None,
    });
    let [low, high] = numbers.fold([f64::MAX, f64::MIN], |[low, high], v| {
        [low.min(v), high.max(v)]
    });
    Range::of([low, high])
}

/// The ranges of the numbers `fields` send, and how many of them a mark carries.
fn ranges_of(fields: &[FieldDef]) -> (usize, Ranges) {
    let mut ranges = Ranges::default();
    let mut count = 0;
    for field in fields {
        for _ in 0..numbers_in(field) {
            if let Some(slot) = ranges.get_mut(count) {
                *slot = range_of(field);
                count += 1;
            }
        }
    }
    (count, ranges)
}

/// A colour in one argument, whose parts stand from `at`.
fn whole_colour(at: usize) -> Kind {
    Kind::Colour {
        at,
        model: ColourModel::Rgb,
        ranges: [Range::BYTE; 3],
    }
}

/// What a parameter carries: what the one control over all its arguments plays, else its numbers.
/// An argument that sends a path variable's value has no control, so it doesn't count
/// (`FieldDef::has_control`). None where the control's numbers lie past those a mark carries and
/// nothing else is left to say.
fn of_parameter(parameter: &ParameterDef) -> Option<Kind> {
    let fields = &parameter.fields;
    let own: Vec<usize> = (0..fields.len())
        .filter(|n| fields[*n].has_control())
        .collect();
    let at = |first: usize| fields[..first].iter().map(numbers_in).sum::<usize>();
    let whole = JointControl::all(fields)
        .find(|(first, joint)| joint.positions(*first).eq(own.iter().copied()));
    if let Some((first, joint)) = whole {
        let at = at(first);
        let taken = &fields[joint.positions(first)];
        let kind = match (joint.kind, taken) {
            (JointKind::Colour(_), [_]) => Some((whole_colour(at), 3)),
            (JointKind::Colour(colour), [a, b, c, ..]) => match [a, b, c].map(range_of) {
                [Some(a), Some(b), Some(c)] => Some((
                    Kind::Colour {
                        at,
                        model: colour.model,
                        ranges: [a, b, c],
                    },
                    3,
                )),
                _ => None,
            },
            (JointKind::Xy, [x, y]) => range_of(x)
                .zip(range_of(y))
                .map(|(x, y)| (Kind::Pad { at, ranges: [x, y] }, 2)),
            (JointKind::Span, [low, _]) => range_of(low).map(|range| (Kind::Span { at, range }, 2)),
            _ => None,
        };
        if let Some((kind, takes)) = kind
            && at + takes <= NUMBERS
        {
            return Some(kind);
        }
    } else if let [only] = own[..] {
        let (field, at) = (&fields[only], at(only));
        if let Some(kind) = of_field(field, at).filter(|_| at + numbers_in(field) <= NUMBERS) {
            return Some(kind);
        }
    }
    let (count, ranges) = ranges_of(fields);
    match count {
        0 => Some(Kind::Word),
        1 => Some(Kind::Number {
            at: 0,
            range: ranges[0],
        }),
        count => Some(Kind::Numbers { count, ranges }),
    }
}

/// What one argument with a control of its own carries, its numbers from `at`.
fn of_field(field: &FieldDef, at: usize) -> Option<Kind> {
    if field.is_colour() {
        return Some(whole_colour(at));
    }
    Some(match (field.control, field.value_type) {
        (Control::Toggle, FieldType::Float | FieldType::Int | FieldType::Bool)
        | (_, FieldType::Bool) => Kind::Switch { at },
        (_, FieldType::Float | FieldType::Int) => Kind::Number {
            at,
            range: range_of(field),
        },
        (_, FieldType::String) => Kind::Word,
        (_, FieldType::Colour) => return None,
    })
}

/// What an event carries: a colour, a switch or a word where that is all it says, as a message
/// with no Surface reads (`by_types`), and else a hit with its numbers.
fn of_event(event: &EventDef) -> Kind {
    match &event.fields[..] {
        [field] if field.is_colour() || field.value_type != FieldType::Float => {
            match of_field(field, 0) {
                Some(kind @ (Kind::Colour { .. } | Kind::Switch { .. } | Kind::Word)) => kind,
                _ => hit(&event.fields),
            }
        }
        fields if !fields.is_empty() && fields.iter().all(|f| numbers_in(f) == 0) => Kind::Word,
        fields => hit(fields),
    }
}

fn hit(fields: &[FieldDef]) -> Kind {
    Kind::Hit {
        ranges: ranges_of(fields).1,
    }
}

// ---- what the types say ----

fn by_types(kind: MessageKind, args: &LastArgs) -> Kind {
    let tag = args.types();
    match tag {
        [b'r'] => return whole_colour(0),
        [b'T' | b'F'] => return Kind::Switch { at: 0 },
        _ => {}
    }
    let mut count = 0;
    let mut ranges = Ranges::default();
    for letter in tag {
        let (numbers, range) = match letter {
            b'i' | b'f' | b'h' | b'd' => (1, None),
            b'T' | b'F' => (1, Some(Range::UNIT)),
            b'r' => (4, Some(Range::BYTE)),
            _ => (0, None),
        };
        for _ in 0..numbers {
            if let Some(slot) = ranges.get_mut(count) {
                *slot = range;
                count += 1;
            }
        }
    }
    let word = count == 0 && args.shown().iter().any(|arg| matches!(arg, Arg::Text(_)));
    match (kind, count) {
        _ if word => Kind::Word,
        (MessageKind::Event, _) | (MessageKind::Parameter, 0) => Kind::Hit { ranges },
        (MessageKind::Parameter, 1) => Kind::Number {
            at: 0,
            range: ranges[0],
        },
        (MessageKind::Parameter, count) => Kind::Numbers { count, ranges },
    }
}

#[cfg(test)]
mod tests;
