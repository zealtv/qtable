//! Where a value a Delivery remembers goes now (decided 2026-12-30): Send All says only addresses the
//! set still uses, and there every value that was remembered, moved by hand or not.
//!
//! **An edit does no work on what is remembered.** Each value keeps how it came (`Origin`): its numbers
//! before a Remap changed them, and the value each variable had, a path's and a Send As's. The first
//! time it is to be said after an edit that changed the ways (`Chains::way`), it takes the way as it is
//! now, up to the Delivery (`Passage::goes_now`): today's path with the variable's value it had, past
//! today's Remaps. What leaves at the address it had is said as it is remembered, which is what the
//! receiver last heard: a bound a hand or an edit has moved since doesn't change it. What leaves
//! elsewhere, or past other Remaps than it did, is what the set would send for it now, and is
//! remembered there from then on.
//!
//! So an address that is only not in use at the moment stays: `/1` of `/{n}` is said as `/1` while `n`
//! stands at 2, for as long as the variable still holds 1. One whose variable has lost the value, whose
//! parameter has gone or has no address any more, is left behind and not said.
//!
//! A Remap switched off or on by hand changes the way as an edit does. Where a lane or a setter switches
//! it both ways are in use, and each value keeps the one it took.
use super::delivery::Value;
use super::*;
use crate::scheduler::parameter_controls::{Control, SourceControls};
use crate::scheduler::variable_address::{Steps, StoredMemo, VariableAddress};
use rosc::OscType;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

/// The variables that made a message's address, and their steps then.
pub(in crate::scheduler) type ByVariables<'a> = Option<(&'a Arc<VariableAddress>, &'a Steps)>;

/// How a value came to where it is, enough to send it again through the ways as they are by then. It is
/// written on every value that passes a Delivery, over the last one's, so an address met before
/// allocates nothing.
#[derive(Debug, Default)]
pub(super) struct Origin {
    /// The `Chains::way` it took.
    pub way: u64,
    route: Option<(Arc<VariableAddress>, Steps)>,
    /// The arguments as they came, while `changed`; else the message still has them.
    came: Vec<OscType>,
    changed: bool,
    past: Vec<Past>,
}

/// A Remap on the way, and what it did.
#[derive(Clone, Debug)]
struct Past {
    track: TrackId,
    device: DeviceId,
    settings: Arc<remap::Settings>,
    on: bool,
    /// It was on, and its Messages named the message.
    picked: bool,
    /// The step of Send As's variable, where it has one and picked the message.
    step: Option<u32>,
}

impl Clone for Origin {
    fn clone(&self) -> Self {
        let mut new = Self::default();
        new.clone_from(self);
        new
    }

    fn clone_from(&mut self, from: &Self) {
        (self.way, self.changed) = (from.way, from.changed);
        self.set_route(
            from.route
                .as_ref()
                .map(|(variables, steps)| (variables, steps)),
        );
        if from.changed {
            self.came.clone_from(&from.came);
        }
        self.past.clone_from(&from.past);
    }
}

impl Origin {
    /// A message sets out: nothing has changed it yet.
    pub fn begin(&mut self, way: u64, route: ByVariables) {
        (self.way, self.changed) = (way, false);
        self.set_route(route);
        self.past.clear();
    }

    fn set_route(&mut self, route: ByVariables) {
        match (&mut self.route, route) {
            (Some((variables, steps)), Some((from, at))) => {
                if !Arc::ptr_eq(variables, from) {
                    *variables = Arc::clone(from);
                }
                *steps = *at;
            }
            (held, route) => {
                *held = route.map(|(variables, steps)| (Arc::clone(variables), *steps))
            }
        }
    }

    /// Note that `processor`, a Remap, comes next for `messages`, and what it finds.
    fn meets(
        &mut self,
        processor: &Processor,
        settings: &Arc<remap::Settings>,
        on: bool,
        step: Option<u32>,
        messages: &[OscMessage],
    ) {
        let picked = on && messages.iter().any(|message| settings.picks(&message.addr));
        if picked
            && !self.changed
            && let Some(message) = messages.first()
        {
            self.came.clone_from(&message.args);
            self.changed = true;
        }
        self.past.push(Past {
            track: processor.track,
            device: processor.device,
            settings: Arc::clone(settings),
            on,
            picked,
            step: step.filter(|_| picked),
        });
    }

    /// Whether `now` took the same Remaps: then what leaves at the same address is still what was said
    /// there.
    pub fn same_remaps(&self, now: &Self) -> bool {
        self.picked().eq(now.picked())
    }

    fn picked(&self) -> impl Iterator<Item = DeviceId> + '_ {
        let picked = self.past.iter().filter(|past| past.picked);
        picked.map(|past| past.device)
    }
}

impl Value<'_> {
    /// Whether it still leaves as one of `to`, which came as `now` says: at its address, with as many
    /// arguments, past the same Remaps.
    pub(super) fn stands_among(&self, to: &[OscMessage], now: &Origin) -> bool {
        let (addr, count) = (&self.message.addr, self.message.args.len());
        let mut to = to.iter();
        to.any(|to| to.addr == *addr && to.args.len() == count) && self.origin.same_remaps(now)
    }
}

/// Take what stands in `out` from `first` on past `processor`, a Remap that is `on`, noting it in
/// `origin` where there is one. Send As's variable stands at `step`, or at what the message's beat finds.
#[allow(clippy::too_many_arguments)]
pub(super) fn past_remap(
    origin: Option<&mut Origin>,
    (processor, settings): (&Processor, &Arc<remap::Settings>),
    on: bool,
    step: Option<u32>,
    (beat, values): (Instant, &Values),
    out: &mut Vec<OscMessage>,
    first: usize,
    mut met: impl FnMut(&OscMessage),
) {
    let parameters = &processor.parameters;
    let step = step.or_else(|| {
        on.then(|| settings.step(parameters, beat, values))
            .flatten()
    });
    if let Some(origin) = origin {
        origin.meets(processor, settings, on, step, &out[first..]);
    }
    if on {
        replace_each(out, first, |message, out| {
            // What came is what its face shows.
            met(&message);
            settings.pass(message, parameters, step, beat, values, out);
        });
    }
}

/// Where each source's values go, by Output: worked out where the set has a Delivery.
#[derive(Debug, Default)]
pub(super) struct Goes {
    strips: HashMap<TrackId, Strips>,
    /// What each stream says, and where. None where its address doesn't resolve.
    streams: HashMap<(TrackId, Source), Option<String>>,
}

/// One track's controls, and which of them is a source's at an Output. Kept from edit to edit while the
/// controls are the same ones.
#[derive(Clone, Debug)]
struct Strips {
    controls: Arc<[Control]>,
    /// Made when a value is first followed, so that an edit doesn't wait for it.
    index: Arc<OnceLock<HashMap<(TrackId, Source), usize>>>,
}

impl Strips {
    fn control(&self, output: TrackId, source: Source) -> Option<&Control> {
        let index = self.index.get_or_init(|| {
            let each = self.controls.iter().enumerate();
            each.map(|(i, control)| ((control.output, control.source), i))
                .collect()
        });
        Some(&self.controls[*index.get(&(output, source))?])
    }
}

impl Goes {
    pub fn of(project: &Project, sources: &[SourceControls], before: Option<&Self>) -> Self {
        let strips = sources.iter().map(|source| {
            let held = before.and_then(|before| before.strips.get(&source.track));
            let same = held.filter(|held| Arc::ptr_eq(&held.controls, &source.controls));
            let strip = same.cloned().unwrap_or_else(|| Strips {
                controls: Arc::clone(&source.controls),
                index: Arc::default(),
            });
            (source.track, strip)
        });
        let mut streams = HashMap::new();
        for track in project.clip_tracks() {
            for device in &track.devices {
                for said in device.kind.stream().iter().flat_map(|decl| &decl.outputs) {
                    let source = Source::generator(track.id, device.id, &said.key);
                    for output in project.routed_outputs(track.id) {
                        let to = project.resolve_event_address(track.id, output.id, &said.address);
                        streams.insert((output.id, source), to);
                    }
                }
            }
        }
        Self {
            strips: strips.collect(),
            streams,
        }
    }

    fn to(&self, output: TrackId, source: Source) -> Option<(&str, Option<&Arc<VariableAddress>>)> {
        if let Some(address) = self.streams.get(&(output, source)) {
            return Some((address.as_deref()?, None));
        }
        let control = self.strips.get(&source.track()?)?.control(output, source)?;
        Some((&control.address, control.variables.as_ref()))
    }

    /// Whether everything both hold goes to the same addresses by both. What only one of them holds
    /// has been told to nobody, or is said by nobody.
    fn same(&self, other: &Self) -> bool {
        let streams = self.streams.iter();
        let mut streams = streams.filter_map(|(key, to)| Some((to, other.streams.get(key)?)));
        streams.all(|(a, b)| a == b)
            && self.strips.iter().all(|(track, strip)| {
                other.strips.get(track).is_none_or(|held| {
                    Arc::ptr_eq(&held.controls, &strip.controls)
                        || (held.controls.len() == strip.controls.len()
                            && (held.controls.iter().zip(&*strip.controls)).all(same_address))
                })
            })
    }
}

fn same_address((a, b): (&Control, &Control)) -> bool {
    (a.output, a.source) == (b.output, b.source)
        && match (&a.variables, &b.variables) {
            (None, None) => a.address == b.address,
            (Some(a), Some(b)) => Arc::ptr_eq(a, b) || a.same_places(b),
            _ => false,
        }
}

/// The number of a set's ways that no other has.
static WAYS: AtomicU64 = AtomicU64::new(1);

impl Chains {
    /// Number the ways: as `before` where nothing remembered would leave otherwise by them.
    pub(super) fn number(&mut self, before: Option<&Self>) {
        let same = |before: &&Self| {
            let same_strip =
                |a: &Strip, b: &Strip| (&a.processors, &a.enters) == (&b.processors, &b.enters);
            let same_goes = match (&self.goes, &before.goes) {
                (Some(a), Some(b)) => a.same(b),
                (None, None) => true,
                _ => false,
            };
            let mut outs = self.outs.iter();
            let mut strips = self.strips.iter();
            same_goes
                && same_strip(&self.main, &before.main)
                && strips.all(|(track, strip)| {
                    let held = before.strips.get(track);
                    held.is_none_or(|held| same_strip(strip, held))
                })
                && outs.all(|out| {
                    let mut held = before.outs.iter();
                    let held = held.find(|held| held.output == out.output);
                    held.is_none_or(|held| held.processors == out.processors)
                })
        };
        self.way = before
            .filter(same)
            .map_or_else(|| WAYS.fetch_add(1, Ordering::Relaxed), |before| before.way);
    }
}

impl Passage {
    /// Whether a value that came as `origin` says would come the same way now.
    pub(super) fn settled(&self, origin: &Origin, beat: Instant, values: &Values) -> bool {
        origin.way == self.chains.way
            && origin.past.iter().all(|past| {
                let on = values.switched_by_hand(past.track, past.device, beat);
                on.is_none_or(|on| on == past.on)
            })
    }

    /// What reaches `delivery` now for a value it remembers, and how it comes. None where the set
    /// doesn't send it any more.
    pub(super) fn goes_now(
        &self,
        delivery: DeviceId,
        value: &Value,
        beat: Instant,
        values: &Values,
    ) -> Option<(Vec<OscMessage>, Origin)> {
        let (source, origin) = (value.source, value.origin);
        let (address, variables) = self.chains.goes.as_ref()?.to(self.output, source)?;
        let came = if origin.changed {
            &origin.came
        } else {
            &value.message.args
        };
        let mut args = came.clone();
        let mut now = Origin::default();
        let mut addr = String::new();
        if let Some(variables) = variables {
            let was = origin.route.as_ref().map(|(was, steps)| (&**was, steps));
            let stand = || variables.steps(values, beat, &mut StoredMemo::default());
            let steps = variables.carried(was, stand)?;
            variables.fill(&steps, &mut args);
            variables.write(&steps, &mut addr);
            now.begin(self.chains.way, Some((variables, &steps)));
        } else {
            addr.push_str(address);
            now.begin(self.chains.way, None);
        }
        let mut out = vec![OscMessage { addr, args }];
        let strip = self.chains.strip(source.track());
        let last = &self.chains.outs[self.out].processors;
        let way = strip.from(source.device()).iter().chain(last);
        for processor in way.take_while(|processor| processor.device != delivery) {
            let Step::Remap(settings) = &processor.step else {
                continue;
            };
            let (track, device) = (processor.track, processor.device);
            let past = origin.past.iter().find(|past| past.device == device);
            let on = (values.switched_by_hand(track, device, beat))
                .or(past.map(|past| past.on))
                .unwrap_or_else(|| values.processor_on(track, device, beat));
            let step = match past.and_then(|past| past.step.zip(past.settings.variable())) {
                Some((step, was)) => match settings.variable() {
                    Some(variable) => Some(was.values.step_in(step, &variable.values)?),
                    None => None,
                },
                None => None,
            };
            let at = (beat, values);
            past_remap(
                Some(&mut now),
                (processor, settings),
                on,
                step,
                at,
                &mut out,
                0,
                |_| (),
            );
        }
        Some((out, now))
    }
}

#[cfg(test)]
mod tests;
