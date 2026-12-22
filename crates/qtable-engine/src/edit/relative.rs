//! `DefinitionEdit::MakeRelative`: turning an imported, absolute definition into a template
//! that each Surface's Path points at one subtree of (decided 2026-12-06). A receiver such as
//! bopOS publishes one shape under `/strings`, `/winds` and `/3`; one definition then serves
//! them all, and a Surface's own Path picks the subtree.
//!
//! The edit's promise is that no recipient's address changes. It is checked, not assumed: the
//! addresses every Surface's entries resolve to are listed before and after (the way playback
//! resolves them), and an edit that moved one is refused with the first few it moved. Only a
//! relative address takes the destination, group and track Paths and the Target Path, so a
//! definition is refused while any of those is set where its Surfaces are, and the user clears
//! them first. (Accepting listed changes could come later, if a real case wants it.)
use super::{EditReport, definition::instance_mut};
use crate::model::*;

fn err(message: impl Into<String>) -> ModelError {
    ModelError(message.into())
}

/// The path an absolute entry address takes under `mount`: what follows it, slash-led. None
/// for an address not strictly under it (`/strings` itself, or `/stringsx/p`).
fn under<'a>(address: &'a str, mount: &str) -> Option<&'a str> {
    address
        .strip_prefix(mount)
        .filter(|rest| rest.starts_with('/'))
}

/// Make the entries of definition `id` under `mount` relative and give every user `mount` as its
/// Target Path, or refuse. Rewrites `project` in place: the caller (`edit::apply`) works on a
/// copy and drops it on refusal.
pub(super) fn make_relative(
    project: &mut Project,
    id: DefinitionId,
    mount: Path,
) -> Result<EditReport, ModelError> {
    if mount.is_empty() {
        return Err(err("a template needs a mount path"));
    }
    let held = project.definitions.get(id).expect("checked by the caller");
    if let Some(source) = &held.source
        && !source.mount.is_empty()
        && source.mount != mount
    {
        return Err(err(format!(
            "the definition is already relative to {}",
            source.mount.as_str()
        )));
    }
    // A Target Path with braces would be overwritten by the mount, and the moved-address check
    // below compares each variable's first value only, so a pinned hit could move unnoticed.
    if project.users_of(id).into_iter().any(|(_, device)| {
        project
            .surface_view(device)
            .is_some_and(|t| t.path().as_str().contains('{'))
    }) {
        return Err(err(
            "a Surface using this definition places a path variable in its Target Path; remove it first",
        ));
    }
    let before = project.entry_addresses(id);

    let mut report = EditReport::default();
    let data = project.definitions.get_mut(id).expect("checked above");
    report.made_relative = make_entries_relative(data, mount.as_str());
    if report.made_relative == 0 {
        return Err(err(format!(
            "no entry of the definition lies under {}",
            mount.as_str()
        )));
    }
    data.source.get_or_insert_with(Default::default).mount = mount.clone();

    for (track, device) in project.users_of(id) {
        let path = &project
            .surface_view(device)
            .expect("a user of the definition")
            .instance
            .path;
        if path != &mount {
            let (track, definitions) = project
                .track_and_definitions_mut(track)
                .expect("a user of the definition");
            instance_mut(track, definitions, device).path = mount.clone();
        }
    }

    let after = project.entry_addresses(id);
    let moved = moved(&before, &after);
    if moved.is_empty() {
        return Ok(report);
    }
    Err(refusal(project, &moved))
}

/// Rewrite each entry the mount covers; how many. An entry that came from a receiver is covered
/// only when its origin lies under the mount as well, so its origin can be kept relative to it
/// (`DefinitionSource::mount`); one whose path was edited away from where it came from stays as
/// it is.
fn make_entries_relative(data: &mut DefinitionData, mount: &str) -> usize {
    let mut count = 0;
    let events = data.events.iter_mut().map(|e| (&mut e.path, &mut e.source));
    let parameters = data
        .parameters
        .iter_mut()
        .map(|p| (&mut p.path, &mut p.source));
    for (path, source) in events.chain(parameters) {
        let OscAddress::Absolute(address) = &*path else {
            continue;
        };
        let Some(rest) = under(address, mount).map(str::to_owned) else {
            continue;
        };
        if let Some(source) = source {
            let Some(origin) = under(&source.origin.full_path, mount).map(str::to_owned) else {
                continue;
            };
            source.origin.full_path = origin;
        }
        *path = OscAddress::Relative(rest);
        count += 1;
    }
    count
}

/// The addresses in `before` that `after` doesn't hold unchanged: the same Surface, recipient and
/// entry, with the address it had, or a different one (or none).
fn moved<'a>(
    before: &'a [EntryAddress],
    after: &'a [EntryAddress],
) -> Vec<(&'a EntryAddress, Option<&'a EntryAddress>)> {
    let index: std::collections::HashMap<_, _> = after
        .iter()
        .map(|a| ((a.device, a.recipient, &a.entry), a))
        .collect();
    before
        .iter()
        .filter_map(|b| {
            let now = index.get(&(b.device, b.recipient, &b.entry)).copied();
            (now.map(|n| &n.address) != Some(&b.address)).then_some((b, now))
        })
        .collect()
}

/// The Path that moves the address `was`, in words, or None. A relative address takes, in the
/// order `Project::inherited_path` composes them, the recipient's Path, the groups' (outer
/// first) and the track's own; the first of those that is set is the cause. When none is, only
/// Target Paths differing from the mount can have moved a relative entry the definition already
/// held.
fn culprit(project: &Project, was: &EntryAddress) -> Option<String> {
    let path_of = |track: &Track| {
        Some(track)
            .filter(|t| !t.path.is_empty())
            .map(|t| format!("{}'s Path ({})", t.name, t.path.as_str()))
    };
    let mut groups: Vec<&Track> = project
        .ancestors(was.track)
        .filter_map(Ancestor::group)
        .collect();
    groups.reverse();
    let own = project
        .track(was.track)
        .filter(|_| was.track != was.recipient);
    project
        .destination(was.recipient)
        .and_then(path_of)
        .or_else(|| groups.into_iter().find_map(path_of))
        .or_else(|| own.and_then(path_of))
}

/// A refusal that leads with the cause and the remedy, short enough for the status bar
/// (decided 2026-12-08): the one Path that would move the addresses, and how many it moves.
fn refusal(project: &Project, moved: &[(&EntryAddress, Option<&EntryAddress>)]) -> ModelError {
    let count = match moved.len() {
        1 => "1 address".to_owned(),
        n => format!("{n} addresses"),
    };
    let cause = moved
        .first()
        .and_then(|(was, _)| culprit(project, was))
        .unwrap_or_else(|| "The Surfaces' own Paths".to_owned());
    err(format!(
        "{cause} would move {count}. Clear it to use a template."
    ))
}

#[cfg(test)]
mod tests {
    use super::under;

    #[test]
    fn an_address_lies_under_a_mount_only_below_a_whole_segment() {
        assert_eq!(under("/strings/p/gain", "/strings"), Some("/p/gain"));
        assert_eq!(under("/a/b/c", "/a/b"), Some("/c"));
        // The mount itself, a longer name sharing its start, and another path are not under it.
        assert_eq!(under("/strings", "/strings"), None);
        assert_eq!(under("/stringsx/p", "/strings"), None);
        assert_eq!(under("/other/p", "/strings"), None);
    }
}
