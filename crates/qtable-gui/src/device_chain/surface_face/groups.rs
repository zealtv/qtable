//! Headings by node on the Surface face, derived from each entry's path (decided 2026-12-09). Display only: nothing is
//! stored, so a saved set holds the same bytes and the clip editor still reads each entry's own name.
//!
//! A group is an entry's path less what every entry shares and less its last segment:
//! `/all/trig/play` and `/all/tilt/gain` share `all`, so they fall under TRIG and TILT. A Surface
//! whose entries all share one parent has no groups, and its face keeps EVENTS and PARAMETERS.
//! This is the one place that derives them; the face's layout and the entry reorder read it.
use qtable_engine::model::SurfaceView;

/// The entries under one heading: indices into the definition's events and parameters, each in
/// definition order. The face shows a group's events first, then its parameters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Group {
    /// Its own heading: the group's segments upper-cased and joined by spaces.
    pub heading: String,
    /// The segments below what every entry shares; empty for entries sitting at the shared parent.
    pub segments: Vec<String>,
    pub events: Vec<usize>,
    pub parameters: Vec<usize>,
}

/// The target's groups in order of first appearance (events before parameters), or None when
/// every entry shares one parent and the face keeps its EVENTS and PARAMETERS headings.
pub(super) fn derive(surface: SurfaceView<'_>) -> Option<Vec<Group>> {
    let events: Vec<&str> = surface.events().iter().map(|e| e.path.text()).collect();
    let parameters: Vec<&str> = surface.parameters().iter().map(|p| p.path.text()).collect();
    derive_paths(&events, &parameters)
}

fn segments(path: &str) -> Vec<&str> {
    path.split('/').filter(|s| !s.is_empty()).collect()
}

pub(super) fn derive_paths(events: &[&str], parameters: &[&str]) -> Option<Vec<Group>> {
    let paths: Vec<Vec<&str>> = events
        .iter()
        .chain(parameters)
        .map(|p| segments(p))
        .collect();
    let (first, rest) = paths.split_first()?;
    // What every entry shares is read over whole paths, so `/kick` and `/kick/level` share
    // `kick` and stay one flat group, as a Surface with an event and its parameters should.
    let shared = rest.iter().fold(first.len(), |shared, other| {
        first
            .iter()
            .zip(other)
            .take(shared)
            .take_while(|(a, b)| a == b)
            .count()
    });
    // The group is what lies between the shared prefix and the entry's own last segment.
    let below = |path: &Vec<&str>| -> Vec<String> {
        let end = path.len().saturating_sub(1);
        path[shared.min(end)..end]
            .iter()
            .map(|s| (*s).to_owned())
            .collect()
    };
    if paths.iter().all(|p| below(p).is_empty()) {
        return None;
    }
    // Entries with nothing below the shared prefix read under its last segment, or ROOT.
    let root = shared
        .checked_sub(1)
        .map_or("ROOT".to_owned(), |at| first[at].to_uppercase());
    let mut groups: Vec<Group> = Vec::new();
    for (at, path) in paths.iter().enumerate() {
        let below = below(path);
        let found = match groups.iter().position(|g| g.segments == below) {
            Some(found) => found,
            None => {
                groups.push(Group {
                    heading: if below.is_empty() {
                        root.clone()
                    } else {
                        below.join(" ").to_uppercase()
                    },
                    segments: below,
                    events: Vec::new(),
                    parameters: Vec::new(),
                });
                groups.len() - 1
            }
        };
        if at < events.len() {
            groups[found].events.push(at);
        } else {
            groups[found].parameters.push(at - events.len());
        }
    }
    Some(groups)
}

/// The groups under each heading: a group of several entries has its own, and neighbours that hold one
/// entry each share one (decided 2026-12-23).
pub(super) fn joined(groups: Vec<Group>) -> Vec<Vec<Group>> {
    let single = |group: &Group| group.events.len() + group.parameters.len() == 1;
    let mut headings: Vec<Vec<Group>> = Vec::new();
    for group in groups {
        match headings.last_mut() {
            Some(last) if single(&group) && last.iter().all(single) => last.push(group),
            _ => headings.push(vec![group]),
        }
    }
    headings
}

/// What a cell's name reads under its heading. Importing names an entry from the last
/// segments of its path that tell it apart ("trig gain"); under TRIG the heading already says
/// "trig", so the title is "gain". An entry with no name reads as its path, so it shows its last
/// segment. Any other name stays as it is.
pub(super) fn short_title(label: &str, segments: &[String], path: &str) -> String {
    let last = path.rsplit('/').find(|s| !s.is_empty()).unwrap_or("");
    if segments.is_empty() || last.is_empty() {
        return label.to_owned();
    }
    if label == path {
        return last.to_owned();
    }
    for words in (1..=segments.len()).rev() {
        let prefix = format!("{} ", segments[segments.len() - words..].join(" "));
        if let Some(rest) = label.strip_prefix(&prefix)
            && rest.starts_with(last)
        {
            return rest.to_owned();
        }
    }
    label.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headings(groups: &[Group]) -> Vec<&str> {
        groups.iter().map(|g| g.heading.as_str()).collect()
    }

    #[test]
    fn entries_under_one_parent_have_no_groups() {
        assert_eq!(derive_paths(&["/kick", "/snare"], &["/level"]), None);
        assert_eq!(derive_paths(&["/all/trig/play"], &["/all/trig/gain"]), None);
        assert_eq!(derive_paths(&[], &[]), None);
        // An event and its parameters under its own address: grid-demo's `/kick`, `/kick/level`.
        assert_eq!(
            derive_paths(&["/kick"], &["/kick/level", "/kick/pan"]),
            None
        );
    }

    #[test]
    fn a_group_is_the_path_less_what_all_share_and_its_last_segment() {
        let groups = derive_paths(
            &["/all/trig/play", "/all/trig/stop", "/all/tilt/start"],
            &["/all/trig/gain", "/all/tilt/gain", "/all/bg/gain"],
        )
        .unwrap();
        assert_eq!(headings(&groups), ["TRIG", "TILT", "BG"]);
        assert_eq!(
            (&groups[0].events[..], &groups[0].parameters[..]),
            (&[0, 1][..], &[0][..])
        );
        assert_eq!(
            (&groups[1].events[..], &groups[1].parameters[..]),
            (&[2][..], &[1][..])
        );
        assert_eq!(
            (&groups[2].events[..], &groups[2].parameters[..]),
            (&[][..], &[2][..])
        );
    }

    #[test]
    fn deeper_groups_join_their_segments_and_a_prefix_one_entry_lacks_is_not_shared() {
        let groups = derive_paths(&["/a/x/y/go", "/a/x/z/go"], &["/a/q/level"]).unwrap();
        assert_eq!(headings(&groups), ["X Y", "X Z", "Q"]);
    }

    #[test]
    fn entries_at_the_shared_parent_read_under_its_last_segment_else_root() {
        let groups = derive_paths(&["/all/master"], &["/all/trig/gain"]).unwrap();
        assert_eq!(headings(&groups), ["ALL", "TRIG"]);
        let groups = derive_paths(&["/kick"], &["/mix/level"]).unwrap();
        assert_eq!(headings(&groups), ["ROOT", "MIX"]);
    }

    #[test]
    fn neighbours_that_hold_one_entry_each_share_a_heading_and_others_keep_theirs() {
        let shared = |events: &[&str], parameters: &[&str]| -> Vec<String> {
            let headings = joined(derive_paths(events, parameters).unwrap());
            let headings = headings.iter().map(|groups| headings_of(groups));
            headings.collect()
        };
        fn headings_of(groups: &[Group]) -> String {
            headings(groups).join(" · ")
        }
        assert_eq!(
            shared(&["/t/stop", "/v/select"], &["/s/volume", "/s/pan"]),
            ["T · V", "S"]
        );
        // One alone between two larger groups keeps its own.
        assert_eq!(
            shared(&["/a/x", "/a/y", "/b/x", "/c/x", "/c/y"], &["/d/x"]),
            ["A", "B", "C", "D"]
        );
        // An event and a parameter of one group are two entries.
        assert_eq!(shared(&["/a/x", "/b/x"], &["/a/y"]), ["A", "B"]);
    }

    #[test]
    fn a_group_keeps_definition_order_inside_it() {
        let groups = derive_paths(&["/d/a/x", "/d/b/x", "/d/a/y"], &[]).unwrap();
        assert_eq!(groups[0].events, [0, 2]);
        assert_eq!(groups[1].events, [1]);
    }

    #[test]
    fn short_titles_drop_the_words_the_heading_says() {
        let trig = vec!["trig".to_owned()];
        assert_eq!(short_title("trig gain", &trig, "/all/trig/gain"), "gain");
        assert_eq!(
            short_title("trig gain (fs)", &trig, "/all/trig/gain"),
            "gain (fs)"
        );
        assert_eq!(short_title("gain", &trig, "/all/trig/gain"), "gain");
        // The importer's tail may hold only some of the group's segments.
        let deep = vec!["voice".to_owned(), "a".to_owned()];
        assert_eq!(short_title("a gain", &deep, "/v/voice/a/gain"), "gain");
        assert_eq!(
            short_title("voice a gain", &deep, "/v/voice/a/gain"),
            "gain"
        );
        // An unnamed entry reads as its path; a name of the user's own stays.
        assert_eq!(
            short_title("/drum/kick", &["drum".to_owned()], "/drum/kick"),
            "kick"
        );
        assert_eq!(
            short_title("Kick drum", &["drum".to_owned()], "/drum/kick"),
            "Kick drum"
        );
        assert_eq!(
            short_title("trig the gain", &trig, "/all/trig/gain"),
            "trig the gain"
        );
        assert_eq!(short_title("master", &[], "/all/master"), "master");
    }
}
