//! A path variable filled from the picked node's like siblings: `/seat/3` among `/seat/0` to
//! `/seat/53` becomes `/seat/{seat}`, `seat` = `0..53`, resting on 3 (decided 2026-12-21).
//!
//! The variable replaces the picked node's own name, the last part of its address. A value
//! promises that every relative entry of the Surface exists at the address it makes, so only
//! siblings of exactly the picked node's shape (`super::shape`), whose names a value can hold,
//! become values; the rest are left out and reported.

use std::collections::HashSet;

use super::{ImportError, ImportRequest, Sibling, find, shape};
use crate::model::{ModelError, PathVariable, ValuePart, VariableKey, VariableValues};
use crate::oscquery::map::Endpoint;
use crate::oscquery::{Fetched, HostInfo};

/// What the picked node's siblings gave a relative import that asked for a path variable.
#[derive(Clone, Debug, PartialEq)]
pub struct ImportVariable {
    /// The variable the Surface declares, resting on the picked node; or why the like siblings
    /// don't fit one (too many names, say), and then the import is relative with no variable.
    pub variable: Result<PathVariable, ModelError>,
    /// The addresses of the siblings left out because they aren't shaped like the picked node,
    /// or have a name a value can't hold, in the tree's order.
    pub unlike: Vec<String>,
}

/// The name a variable for the node at `pick` takes unless the user gives one: its parent's name
/// (`seat` for `/seat/3`) made to fit a variable's name (lower-case letters, digits, `_`, `-`),
/// or `var`, the name + Var gives, where the parent is the tree's root or its name leaves nothing.
pub fn variable_name(pick: &str) -> String {
    let parent = pick
        .rsplit_once('/')
        .map_or("", |(parent, _)| parent.rsplit('/').next().unwrap_or(""));
    let name: String = parent
        .to_lowercase()
        .chars()
        .map(|c| match c {
            'a'..='z' | '0'..='9' | '_' | '-' => c,
            _ => '-',
        })
        .collect();
    if name.contains(|c: char| c.is_ascii_alphanumeric()) {
        name
    } else {
        "var".to_owned()
    }
}

/// The Target Path of the node at `pick` with its own name replaced by the variable `name`:
/// `/seat/{seat}`.
pub(super) fn braced(pick: &str, name: &str) -> String {
    let (parent, _) = pick.rsplit_once('/').unwrap_or_default();
    format!("{parent}/{{{name}}}")
}

/// The variable `name` over the like siblings of the node at `pick`, whose shape is `picked`.
/// Refused when no sibling is shaped like it.
pub(super) fn from_siblings(
    name: &str,
    pick: &str,
    picked: &HashSet<(String, String)>,
    (fetched, root): (&Fetched, &str),
    (host_info, endpoint): (Option<&HostInfo>, &Endpoint),
    request: &ImportRequest,
) -> Result<ImportVariable, ImportError> {
    let (parent, own) = pick.rsplit_once('/').unwrap_or_default();
    let above = if parent.is_empty() { "/" } else { parent };
    let children = find(&fetched.tree.root, root, above)
        .and_then(|node| node.contents())
        .unwrap_or_default();
    let mut like = Vec::new();
    let mut unlike = Vec::new();
    for (child, node) in children {
        let at = format!("{parent}/{child}");
        let is_like = child == own
            || (holds(child) && {
                let sibling = Sibling {
                    node,
                    at: &at,
                    mount: pick,
                };
                shape(&sibling.own(host_info, endpoint, request), &at) == *picked
            });
        if is_like {
            like.push(child.as_str());
        } else {
            unlike.push(at);
        }
    }
    if like.len() < 2 {
        return Err(ImportError::NoLikeSibling(pick.to_owned()));
    }
    let mut variable = PathVariable::new(VariableKey::fresh(&[], name), name, folded(&like));
    let variable = variable.validate().map(|()| {
        if let Some(value) = variable.values.value_of(own) {
            variable.set_current(value);
        }
        variable
    });
    Ok(ImportVariable { variable, unlike })
}

/// Whether a variable can hold `name` as a value: one that is no part of an address, or reads as a
/// range (`1..2`), would cost the variable every other value.
fn holds(name: &str) -> bool {
    VariableValues::from_parts(vec![ValuePart::Name(name.to_owned())])
        .validate()
        .is_ok()
}

/// `names` as a variable's values, in order: each run of whole numbers counting up by one is a
/// range, and anything else a name, a lone number included, as the Values field reads one typed.
fn folded(names: &[&str]) -> VariableValues {
    let mut parts: Vec<ValuePart> = Vec::new();
    for name in names {
        let extended = whole_number(name).and_then(|n| {
            let (first, last) = match parts.last()? {
                ValuePart::Range(first, last) => (*first, *last),
                ValuePart::Name(name) => whole_number(name).map(|n| (n, n))?,
            };
            (last.checked_add(1) == Some(n)).then_some(ValuePart::Range(first, n))
        });
        match extended {
            Some(range) => *parts.last_mut().expect("extends the last part") = range,
            None => parts.push(ValuePart::Name((*name).to_owned())),
        }
    }
    VariableValues::from_parts(parts)
}

/// The number `name` spells, when it is written as a range would send it: `01` and `+1` are names.
fn whole_number(name: &str) -> Option<u32> {
    name.parse().ok().filter(|n: &u32| n.to_string() == name)
}

#[cfg(test)]
mod tests {
    use super::{braced, folded, variable_name};

    #[test]
    fn runs_of_whole_numbers_fold_into_ranges_and_the_rest_stay_names_in_order() {
        let text = |names: &[&str]| {
            let values = folded(names);
            values.validate().unwrap();
            // What the Values field shows reads back as the same values.
            assert_eq!(
                crate::model::VariableValues::parse(&values.text()).unwrap(),
                values
            );
            values.text()
        };
        assert_eq!(text(&["0", "1", "2", "3", "all"]), "0..3, all");
        assert_eq!(text(&["strings", "brass", "all"]), "strings, brass, all");
        // The tree's order holds: a server that sorts names as text gives several runs.
        assert_eq!(
            text(&["0", "1", "10", "11", "2", "3"]),
            "0..1, 10..11, 2..3"
        );
        // A lone number, a leading zero and a number past the largest are names.
        assert_eq!(text(&["7", "9"]), "7, 9");
        assert_eq!(text(&["01", "02"]), "01, 02");
        assert_eq!(
            text(&["4294967294", "4294967295", "4294967296"]),
            "4294967294..4294967295, 4294967296"
        );
    }

    #[test]
    fn a_variable_is_named_after_the_parent_made_to_fit_or_var_at_the_root() {
        for (pick, name, path) in [
            ("/seat/3", "seat", "/seat/{seat}"),
            (
                "/composition/layers/1",
                "layers",
                "/composition/layers/{layers}",
            ),
            ("/3", "var", "/{var}"),
            ("/Main.Bus:2/1", "main-bus-2", "/Main.Bus:2/{main-bus-2}"),
            ("/日本/1", "var", "/日本/{var}"),
        ] {
            assert_eq!(variable_name(pick), name, "{pick}");
            assert_eq!(braced(pick, name), path);
            crate::model::validate_variable_name(&variable_name(pick)).unwrap();
        }
    }
}
