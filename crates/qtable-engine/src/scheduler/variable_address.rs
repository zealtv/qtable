//! Parameters under a variable path (`/{box}/gain`) follow the variable (decided 2026-12-09).
//!
//! A parameter's control carries its address with the braces in place and which variable fills
//! each. Its slot resolves the address at every send, at that send's own beat: the send instant
//! less the route's delay, the instant a parameter's own value is sampled. There the variable
//! takes what automation or a hand gives it, read to the nearest step, else the value stored
//! then. So a track delay shifts the parameter and the variable together, an envelope step on
//! the send's tick applies before it, and every output sends to the same address.
//!
//! A change of the variable sends nothing by itself: it routes the parameter's next send. The
//! slot keeps the address of its last send beside its value (as the steps that made it), so a
//! value counts as already sent, or inside the Threshold, only against a send to the same
//! address.
use std::sync::{Arc, Weak};
use std::time::Instant;

use super::values::{InForce, Values};
use crate::model::{DeviceRef, FieldDef, ParameterRef, PathVariable, Project};

/// Each placed variable's step (`VariableValues::quantised_step`), in the Surface's variable
/// order, 0 for a variable the address doesn't place: the address a send resolves to, without its
/// text.
pub(super) type Steps = [u32; FieldDef::MAX_ARGUMENTS];

/// What `VariableAddress::steps` remembers between sends: the project whose stored values it last
/// read, and the steps they gave. The project is held weakly, which keeps its allocation from
/// being reused while held, so a pointer match is the same project; dropping it never frees the
/// project itself.
#[derive(Default)]
pub(super) struct StoredMemo {
    from: Weak<Project>,
    steps: Steps,
}

#[cfg(test)]
impl StoredMemo {
    /// Overwrite the remembered steps, keeping the project: shows whether a read used them.
    pub fn remember_for_test(&mut self, steps: Steps) {
        self.steps = steps;
    }
}

/// A parameter address that holds path variables: literal text, and between each two pieces the
/// variable whose value goes there.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct VariableAddress {
    /// The Surface's `TARGET_PATH` parameter, which holds its variables.
    parameter: ParameterRef,
    /// The text around the braces: one more piece than `braces`.
    texts: Box<[Box<str>]>,
    /// For each brace, in order, the index in `variables` of the variable that fills it.
    braces: Box<[usize]>,
    /// The indexes the braces name, each once: only these variables decide the address.
    placed: Box<[usize]>,
    /// The Surface's variables as the controls were built.
    variables: Arc<[PathVariable]>,
    /// Each variable's stored value then: what a send takes where nothing in force says more.
    stored: Steps,
}

impl VariableAddress {
    /// `address`, a parameter's full address with the Target Path's braces in place, filled from
    /// `variables` (the Surface's, at most `FieldDef::MAX_ARGUMENTS`), which `parameter` holds.
    /// None where it holds no brace, or a brace that names none of them or doesn't close
    /// (validation refuses both).
    pub fn new(
        address: &str,
        parameter: ParameterRef,
        variables: &Arc<[PathVariable]>,
    ) -> Option<Self> {
        if variables.len() > FieldDef::MAX_ARGUMENTS {
            return None;
        }
        let mut texts = Vec::new();
        let mut braces = Vec::new();
        for part in crate::model::brace_parts(address).ok()? {
            match part {
                Err(text) => texts.push(Box::from(text)),
                Ok(name) => braces.push(variables.iter().position(|v| v.name == name)?),
            }
        }
        if braces.is_empty() {
            return None;
        }
        let mut placed: Vec<usize> = Vec::new();
        for &i in &braces {
            if !placed.contains(&i) {
                placed.push(i);
            }
        }
        let mut stored = [0; FieldDef::MAX_ARGUMENTS];
        for &i in &placed {
            let variable = &variables[i];
            stored[i] = variable
                .current_step_in(&variable.values)
                .unwrap_or_else(|| variable.values.quantised_step(f64::NAN));
        }
        Some(Self {
            parameter,
            texts: texts.into(),
            braces: braces.into(),
            placed: placed.into(),
            variables: Arc::clone(variables),
            stored,
        })
    }

    /// Whether `other` places the same variables, with the same sets of values, in the same
    /// text: then equal steps make equal addresses under both, whatever each one stored.
    pub fn same_places(&self, other: &Self) -> bool {
        self.texts == other.texts
            && self.braces == other.braces
            && self.variables.len() == other.variables.len()
            && self
                .variables
                .iter()
                .zip(other.variables.iter())
                .all(|(a, b)| a.key == b.key && a.values == b.values)
    }

    /// Each placed variable's step at the musical instant `musical`: what automation (the
    /// override, the envelope or the held value, plus any offset) gives it then, read to the
    /// nearest step, else the value stored then. A value stored then that this set no longer
    /// holds, and an instant nothing answers for, take the value stored when the controls were
    /// built. A variable the address doesn't place never moves it. `memo` keeps the stored
    /// values' steps per project, so a project is read once, not at every send. Allocates
    /// nothing.
    pub fn steps(&self, values: &Values, musical: Instant, memo: &mut StoredMemo) -> Steps {
        let mut steps = self.stored;
        let mut numbers = [0.0; FieldDef::MAX_ARGUMENTS];
        match values.in_force(&self.parameter, musical, &mut numbers) {
            InForce::Indexed(positions) => {
                for (number, position) in numbers.iter().zip(positions) {
                    if let Some(&i) = self
                        .placed
                        .iter()
                        .find(|&&i| self.variables[i].key.0 == position.key.field.0)
                    {
                        steps[i] = self.variables[i].values.quantised_step(*number);
                    }
                }
            }
            InForce::Stored(project) => {
                if std::ptr::eq(memo.from.as_ptr(), Arc::as_ptr(project)) {
                    return memo.steps;
                }
                let DeviceRef::Chain(device) = self.parameter.device;
                let then = project
                    .track(self.parameter.track)
                    .and_then(|track| track.surface_view(&project.definitions, device));
                if let Some(then) = then {
                    for &i in &self.placed {
                        let variable = &self.variables[i];
                        if let Some(held) = then
                            .variable(&variable.key)
                            .and_then(|held| held.current_step_in(&variable.values))
                        {
                            steps[i] = held;
                        }
                    }
                }
                *memo = StoredMemo {
                    from: Arc::downgrade(project),
                    steps,
                };
            }
            InForce::Unknown => {}
        }
        steps
    }

    /// The steps a send takes where no instant can be named (one before the clock's start).
    pub fn stored(&self) -> Steps {
        self.stored
    }

    /// Write the address `steps` give into `out`, replacing what it held. Allocates only when
    /// `out` must grow.
    pub fn write(&self, steps: &Steps, out: &mut String) {
        out.clear();
        for (i, text) in self.texts.iter().enumerate() {
            out.push_str(text);
            if let Some(&variable) = self.braces.get(i) {
                self.variables[variable]
                    .values
                    .push_step(steps[variable], out);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{
        DeviceId, ParameterKey, PathValue, TARGET_PATH, TrackId, VariableKey, VariableValues,
    };

    fn variables() -> Arc<[PathVariable]> {
        let mut group = PathVariable::new(
            VariableKey("group".into()),
            "group",
            VariableValues::parse("strings, brass, all").unwrap(),
        );
        group.set_current(PathValue::String("all".into()));
        vec![
            PathVariable::new(
                VariableKey("box".into()),
                "box",
                VariableValues::parse("0..48").unwrap(),
            ),
            group,
        ]
        .into()
    }

    fn parameter() -> ParameterRef {
        ParameterRef {
            track: TrackId(1),
            device: DeviceRef::Chain(DeviceId(1)),
            key: ParameterKey(TARGET_PATH.into()),
        }
    }

    #[test]
    fn steps_write_the_address_with_no_brace_left() {
        let address =
            VariableAddress::new("/out/{group}/box{box}/gain", parameter(), &variables()).unwrap();
        let mut out = String::new();
        address.write(&address.stored(), &mut out);
        assert_eq!(out, "/out/all/box0/gain");
        let mut steps = address.stored();
        steps[0] = 48;
        steps[1] = 1;
        address.write(&steps, &mut out);
        assert_eq!(out, "/out/brass/box48/gain");
        // Nothing indexes the variables and no project is known: the stored values stand.
        let now = Instant::now();
        assert_eq!(
            address.steps(&Values::default(), now, &mut StoredMemo::default()),
            address.stored()
        );
    }

    #[test]
    fn a_mixed_set_writes_each_value_by_its_index() {
        let mut var = PathVariable::new(
            VariableKey("var".into()),
            "var",
            VariableValues::parse("0..3, all, g1").unwrap(),
        );
        var.set_current(PathValue::String("all".into()));
        let variables: Arc<[PathVariable]> = vec![var].into();
        let address = VariableAddress::new("/box/{var}/gain", parameter(), &variables).unwrap();
        assert_eq!(address.stored()[0], 4, "all is the fifth value");
        let mut out = String::new();
        let written: Vec<String> = (0..6)
            .map(|step| {
                let mut steps = address.stored();
                steps[0] = step;
                address.write(&steps, &mut out);
                out.clone()
            })
            .collect();
        assert_eq!(
            written,
            ["0", "1", "2", "3", "all", "g1"].map(|v| format!("/box/{v}/gain"))
        );
    }

    #[test]
    fn an_address_needs_a_brace_naming_a_variable() {
        assert!(VariableAddress::new("/out/gain", parameter(), &variables()).is_none());
        assert!(VariableAddress::new("/{row}/gain", parameter(), &variables()).is_none());
        assert!(VariableAddress::new("/{box/gain", parameter(), &variables()).is_none());
    }
}
