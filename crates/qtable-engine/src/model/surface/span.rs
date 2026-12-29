//! A span: a low and a high over one range, and the rule that low never stands above high.
//!
//! The rule is of the two numbers together, so no argument's own spec can hold it. It lives here once
//! (`JointKind::order`), and every way in calls it: an edit of the definition, a value a hand, a mapping
//! or another client sets, what two lanes make when they join, and what the scheduler sends. A set file
//! that breaks it is refused, as one with a value out of its range is (`JointKind::check_order`).
use super::*;
use std::cmp::Ordering;

/// How firmly each end stands when two of them would cross.
pub type Firmness = u8;

impl JointKind {
    /// Whether its two numbers keep an order between them.
    pub fn keeps_order(self) -> bool {
        self == Self::Span
    }

    fn crossed(self, numbers: &[f64]) -> bool {
        self.keeps_order() && numbers[0] > numbers[1]
    }

    /// Puts a whole value in order: where low would stand above high, the end that is less firm stops at
    /// the other, and two that are as firm as each other trade places. Says whether it changed anything.
    pub fn order(self, numbers: &mut [f64], firm: impl Fn(usize) -> Firmness) -> bool {
        if !self.crossed(numbers) {
            return false;
        }
        match firm(0).cmp(&firm(1)) {
            Ordering::Less => numbers[0] = numbers[1],
            Ordering::Greater => numbers[1] = numbers[0],
            Ordering::Equal => numbers.swap(0, 1),
        }
        true
    }

    /// Refuses a value out of order, `place` saying whose it is, so that a file edited by hand can be
    /// put right.
    pub(crate) fn check_order(
        self,
        numbers: &[f64],
        place: impl FnOnce() -> String,
    ) -> ModelResult {
        if !self.crossed(numbers) {
            return Ok(());
        }
        Err(ModelError(format!(
            "{} {}: low {} is above high {}",
            self.name(),
            place(),
            numbers[0],
            numbers[1]
        )))
    }
}

/// What a refusal calls the control over `taken`: its arguments, by the keys a set file has them under.
pub(super) fn named(taken: &[FieldDef]) -> String {
    let keys: Vec<_> = taken.iter().map(|field| field.key.0.as_str()).collect();
    keys.join(" ")
}

impl JointControl {
    /// The two ends of each span among `fields`, low first.
    pub fn spans(fields: &[FieldDef]) -> impl Iterator<Item = [usize; 2]> + '_ {
        Self::all(fields)
            .filter(|(_, joint)| joint.kind.keeps_order())
            .map(|(first, _)| [first, first + 1])
            .filter(|ends| ends[1] < fields.len())
    }

    /// The other end of the span that takes the argument at `position`.
    pub(crate) fn other_end(fields: &[FieldDef], position: usize) -> Option<usize> {
        let [low, high] = Self::spans(fields).find(|ends| ends.contains(&position))?;
        Some(if position == low { high } else { low })
    }
}

/// A window of two numbers in a range, for the hand or the knob that slides it: the width holds, and it
/// stops where either end meets the range's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Window {
    pub ends: [f64; 2],
    pub range: [f64; 2],
}

impl Window {
    /// How far its low end can go: the range less its own width.
    fn room(self) -> f64 {
        (self.range[1] - self.range[0]) - (self.ends[1] - self.ends[0])
    }

    /// Where it stands in the room it has, from 0 to 1; 0 where it fills the range.
    pub fn place(self) -> f64 {
        let room = self.room();
        if room > 0.0 {
            ((self.ends[0] - self.range[0]) / room).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    /// The window at `place` of the room it has.
    pub fn at(self, place: f64) -> [f64; 2] {
        self.from_low(self.range[0] + place.clamp(0.0, 1.0) * self.room().max(0.0))
    }

    /// The window with its low end at `low`, as near as the range lets it.
    pub fn from_low(self, low: f64) -> [f64; 2] {
        let [least, most] = self.range;
        let width = self.ends[1] - self.ends[0];
        if low + width >= most {
            [(most - width).max(least), most]
        } else {
            let low = low.max(least);
            [low, low + width]
        }
    }
}

impl SurfaceValues {
    /// Puts the values held for each span of `fields`, the arguments of `entry`, in order.
    pub(crate) fn order_spans(&mut self, entry: &EntryKey, fields: &[FieldDef]) {
        for ends in JointControl::spans(fields) {
            let ends = ends.map(|end| &fields[end]);
            let mut numbers = ends.map(|end| self.number_or_default(entry, end));
            if JointKind::Span.order(&mut numbers, |_| 0) {
                for (end, number) in ends.into_iter().zip(numbers) {
                    self.set_number(entry, &end.key, number);
                }
            }
        }
    }

    fn number_or_default(&self, entry: &EntryKey, field: &FieldDef) -> f64 {
        let held = self.get(entry, &field.key).and_then(CurrentValue::number);
        held.unwrap_or_else(|| field.default_value())
    }

    pub(super) fn check_spans(&self, entry: &EntryKey, fields: &[FieldDef]) -> ModelResult {
        for [low, high] in JointControl::spans(fields) {
            let numbers = [low, high].map(|end| self.number_or_default(entry, &fields[end]));
            JointKind::Span.check_order(&numbers, || {
                format!("{} ({})", entry.0, named(&fields[low..=high]))
            })?;
        }
        Ok(())
    }
}

impl Project {
    /// The two ends of each span of `parameter`, low first. Most parameters have none.
    fn span_ends(&self, parameter: &ParameterRef) -> Vec<[FieldKey; 2]> {
        let DeviceRef::Chain(device) = parameter.device;
        let fields = self
            .track(parameter.track)
            .and_then(|track| track.device(device)?.surface_view(&self.definitions))
            .and_then(|surface| Some(&surface.parameter(&parameter.key)?.fields));
        let Some(fields) = fields else {
            return Vec::new();
        };
        JointControl::spans(fields)
            .map(|ends| ends.map(|end| fields[end].key.clone()))
            .collect()
    }

    /// Stops each end of a span that `values` sets at the other end where that stands: at what
    /// `in_force` says, which a clip may drive, else at the value stored. Where `values` sets both,
    /// crossed ends trade places. A value out of its range stays, for the edit to refuse.
    pub fn stop_ends(
        &self,
        parameter: &ParameterRef,
        values: &mut [(FieldKey, f64)],
        in_force: impl Fn(&FieldRef) -> Option<f64>,
    ) {
        for ends in self.span_ends(parameter) {
            let set = ends
                .each_ref()
                .map(|end| values.iter().position(|(key, _)| key == end));
            let mut numbers = [0.0; 2];
            for ((number, end), set) in numbers.iter_mut().zip(ends).zip(set) {
                let field = FieldRef {
                    parameter: parameter.clone(),
                    field: end,
                };
                let Some(stored) = self.field(&field) else {
                    return;
                };
                *number = match set {
                    Some(at) => values[at].1,
                    None => in_force(&field).unwrap_or(stored.value),
                };
                if stored.spec.check(*number).is_err() {
                    return;
                }
            }
            if JointKind::Span.order(&mut numbers, |end| Firmness::from(set[end].is_none())) {
                for (number, set) in numbers.into_iter().zip(set) {
                    if let Some(at) = set {
                        values[at].1 = number;
                    }
                }
            }
        }
    }

    /// The stored values that put the spans of `parameter` in order once the arguments `set` names were
    /// written. An end that was set stands and pushes the other: a client has already stopped it at the
    /// value in force there (`stop_ends`), which the stored one need not be while a clip drives it.
    pub(in crate::model) fn pushed_ends(
        &self,
        parameter: &ParameterRef,
        set: impl Fn(&FieldRef) -> bool,
    ) -> Vec<(FieldKey, f64)> {
        let mut pushed = Vec::new();
        for ends in self.span_ends(parameter) {
            let ends = ends.map(|field| FieldRef {
                parameter: parameter.clone(),
                field,
            });
            let numbers = ends.each_ref().map(|end| self.field(end).map(|f| f.value));
            let [Some(low), Some(high)] = numbers else {
                continue;
            };
            let mut numbers = [low, high];
            if JointKind::Span.order(&mut numbers, |end| Firmness::from(set(&ends[end]))) {
                pushed.extend(ends.into_iter().map(|end| end.field).zip(numbers));
            }
        }
        pushed
    }
}

#[cfg(test)]
#[path = "span_tests.rs"]
mod tests;
