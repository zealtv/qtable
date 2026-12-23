//! `qtable import <project.qtable> <url> --track <track>[=<path>] …`: read a receiver's OSCQuery
//! namespace and add it to a set as one edit, then save the set. Everything it decides is the
//! engine's (`oscquery::plan`, `ProjectEdit::ImportReceiver`); this only asks for the words a
//! person types and says what happened.
use std::collections::BTreeMap;
use std::path::PathBuf;

use qtable_engine::edit::{self, ProjectEdit};
use qtable_engine::file;
use qtable_engine::model::Track;
use qtable_engine::oscquery::{
    self, FormChoice, FormStatus, ImportRequest, ImportTrack, ImportVariable, Limits, NoticeCode,
    OutputChoice,
};

use super::parse::{Selector, parse_selector, resolve_track};

pub(super) const USAGE: &str = "\
usage: qtable import <project.qtable> <url> --track <track>[=<path>] [options]

  --track <track>[=<path>]  a clip track (name or position) to place a Control Surface on,
                            with the Target Path it drives; repeat for more tracks
  --pick <path>             import only the subtree at this address (/strings)
  --relative                with --pick: make the definition relative to the picked subtree,
                            shared by every track; each track's path picks its target, the
                            picked one by default (--template means the same)
  --variable <name>         with --relative and one --track: put a variable of this name in
                            place of the picked node's own name in the Target Path, holding the
                            names of the siblings shaped like it (/seat/3 gives /seat/{name})
  --form <path>:<type>      import an overload of the node at <path> as an event as well
                            (/p/x:ff; /p/x: for an empty TYPE); repeat for more. A node
                            imports its own form only unless its overloads are named here
  --output new|none|<name>  the Output to send to: a new one from the receiver's HOST_INFO
                            (the default), none, or one already in the set (by name);
                            the tracks route to it, as ticking it in their route does
  --dry-run                 say what would happen and save nothing";

/// What the command line asked for.
#[derive(Debug, PartialEq)]
pub(super) struct ImportArgs {
    pub project: PathBuf,
    pub url: String,
    pub tracks: Vec<(Selector, Option<String>)>,
    pub pick: Option<String>,
    pub relative: bool,
    pub variable: Option<String>,
    pub forms: Vec<FormChoice>,
    pub output: OutputArg,
    pub dry_run: bool,
}

#[derive(Debug, PartialEq)]
pub(super) enum OutputArg {
    New,
    None,
    Named(String),
}

/// The words after `import`.
pub(super) fn parse_import_args(args: &[String]) -> Result<ImportArgs, String> {
    let mut positional = Vec::new();
    let mut parsed = ImportArgs {
        project: PathBuf::new(),
        url: String::new(),
        tracks: Vec::new(),
        pick: None,
        relative: false,
        variable: None,
        forms: Vec::new(),
        output: OutputArg::New,
        dry_run: false,
    };
    let mut words = args.iter();
    while let Some(word) = words.next() {
        let mut value = |flag: &str| {
            words
                .next()
                .cloned()
                .ok_or_else(|| format!("{flag} needs a value"))
        };
        match word.as_str() {
            "--track" => {
                let value = value("--track")?;
                let (track, path) = match value.split_once('=') {
                    Some((track, path)) => (track, Some(path.to_owned())),
                    None => (value.as_str(), None),
                };
                parsed.tracks.push((parse_selector(&[track.trim()])?, path));
            }
            "--pick" => parsed.pick = Some(value("--pick")?),
            "--relative" | "--template" => parsed.relative = true,
            "--variable" => parsed.variable = Some(value("--variable")?),
            "--form" => {
                let value = value("--form")?;
                // A TYPE holds no colon, so the last one ends the path.
                let Some((path, form)) = value.rsplit_once(':') else {
                    return Err(format!("--form {value}: expected <path>:<type>"));
                };
                parsed.forms.push(FormChoice {
                    full_path: path.to_owned(),
                    form: form.to_owned(),
                });
            }
            "--output" => {
                parsed.output = match value("--output")?.as_str() {
                    "new" => OutputArg::New,
                    "none" => OutputArg::None,
                    name => OutputArg::Named(name.to_owned()),
                }
            }
            "--dry-run" => parsed.dry_run = true,
            flag if flag.starts_with("--") => return Err(format!("unknown option {flag}")),
            _ => positional.push(word.clone()),
        }
    }
    let [project, url] = positional.as_slice() else {
        return Err("expected a project file and a URL".to_owned());
    };
    parsed.project = PathBuf::from(project);
    parsed.url = url.clone();
    if parsed.tracks.is_empty() {
        return Err("choose at least one --track".to_owned());
    }
    if parsed.relative && parsed.pick.is_none() {
        return Err("--relative needs --pick, the subtree to be relative to".to_owned());
    }
    if parsed.variable.is_some() {
        if !parsed.relative {
            return Err("--variable needs --relative".to_owned());
        }
        if parsed.tracks.len() > 1 || parsed.tracks[0].1.is_some() {
            return Err(
                "--variable needs a single --track, with no =<path>: the variable makes the \
                 Target Path"
                    .to_owned(),
            );
        }
    }
    Ok(parsed)
}

/// The report lines for `plan`'s mapping, then the one summary line each of left-out forms and
/// notices, grouped by their codes.
fn report(mapping: &oscquery::Mapping, out: &mut Vec<String>) {
    let definition = &mapping.definition;
    out.push(format!(
        "Receiver {:?}: {} parameter(s), {} event(s), {} left out, {} notice(s)",
        definition.name,
        definition.parameters.len(),
        definition.events.len(),
        mapping.skipped.len(),
        mapping.notices.len(),
    ));
    let mut skipped: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for skip in &mapping.skipped {
        skipped
            .entry(skip.reason.code())
            .or_default()
            .push(&skip.path);
    }
    for (code, paths) in skipped {
        out.push(format!("  left out ({code}): {}", examples(&paths)));
    }
    let mut notices: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for notice in &mapping.notices {
        notices
            .entry(notice.code.code())
            .or_default()
            .push(&notice.path);
    }
    for (code, paths) in notices {
        out.push(format!("  notice ({code}): {}", examples(&paths)));
    }
    let offered: Vec<String> = (mapping.forms.iter())
        .flat_map(|at| {
            (at.forms.iter())
                .filter(|f| f.status == FormStatus::Offered)
                .map(|f| format!("{}:{}", at.path, f.source_type.as_deref().unwrap_or("")))
        })
        .collect();
    if !offered.is_empty() {
        let offered: Vec<&str> = offered.iter().map(String::as_str).collect();
        out.push(format!(
            "  overloads not imported (--form <path>:<type> adds one): {}",
            examples(&offered)
        ));
    }
}

/// What the picked node's siblings gave the Surface whose Target Path is `path`.
fn report_variable(found: &ImportVariable, path: &str, out: &mut Vec<String>) {
    out.push(match &found.variable {
        Ok(variable) => format!(
            "Target Path {path}: {} = {}, starting on {}",
            variable.name,
            variable.values.text(),
            variable.current().text(),
        ),
        Err(why) => format!("No variable, Target Path {path}: {why}"),
    });
    if !found.unlike.is_empty() {
        let unlike: Vec<&str> = found.unlike.iter().map(String::as_str).collect();
        out.push(format!("  unlike siblings left out: {}", examples(&unlike)));
    }
}

/// `paths` as the count and the first few.
fn examples(paths: &[&str]) -> String {
    const SHOWN: usize = 3;
    let shown = paths[..paths.len().min(SHOWN)].join(", ");
    match paths.len() {
        n if n > SHOWN => format!("{n}: {shown}, …"),
        1 => shown,
        n => format!("{n}: {shown}"),
    }
}

/// Run the import, returning the report to print. A dry run reads the receiver and checks the
/// edit against the set, and saves nothing.
pub(super) fn run_import(args: &ImportArgs) -> Result<Vec<String>, String> {
    let mut project = file::load(&args.project).map_err(|e| e.to_string())?;
    let fetched = oscquery::fetch(&args.url, &Limits::default()).map_err(|e| e.to_string())?;
    let clip_tracks: Vec<&Track> = project.clip_tracks().collect();
    let tracks = args
        .tracks
        .iter()
        .map(|(selector, path)| {
            let id = resolve_track(selector, &clip_tracks)?;
            Ok(match path {
                Some(path) => ImportTrack::at(id, path.clone()),
                None => ImportTrack::new(id),
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let output = match &args.output {
        OutputArg::New => OutputChoice::New,
        OutputArg::None => OutputChoice::None,
        OutputArg::Named(name) => OutputChoice::Existing(
            project
                .outputs
                .iter()
                .find(|o| o.name.eq_ignore_ascii_case(name))
                .map(|o| o.id)
                .ok_or_else(|| format!("unknown output: {name:?}"))?,
        ),
    };
    let request = ImportRequest {
        tracks,
        pick: args.pick.clone(),
        relative: args.relative,
        variable: args.variable.clone(),
        forms: args.forms.clone(),
        output,
        fetched_at: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok()
            .map(|d| d.as_secs()),
        ..ImportRequest::default()
    };
    let plan = oscquery::plan(&project, &fetched, &request).map_err(|e| e.to_string())?;
    let mut lines = Vec::new();
    report(&plan.mapping, &mut lines);
    let ProjectEdit::ImportReceiver(import) = &plan.edit else {
        unreachable!("plan makes an ImportReceiver");
    };
    lines.push(match &import.output {
        edit::ImportOutput::None => match plan.mapping.notices.iter().find(|n| {
            matches!(
                n.code,
                NoticeCode::TcpUnsupported
                    | NoticeCode::InvalidDestination
                    | NoticeCode::HostInfoUnavailable
            )
        }) {
            Some(why) => format!("No Output ({}): {}", why.code.code(), why.detail),
            None => "No Output".to_owned(),
        },
        edit::ImportOutput::New { name, destination } => format!(
            "New Output {name:?}: {}:{}",
            destination.host, destination.port
        ),
        edit::ImportOutput::Existing(output) => {
            let name = project.output(*output).map_or("", |o| o.name.as_str());
            format!("Output {name:?} as it is")
        }
    });
    if let Some(found) = &plan.variable {
        report_variable(found, import.surfaces[0].path.as_str(), &mut lines);
    }
    let edit = plan.edit;
    // A refused edit leaves the set as it was: `apply` works on a copy.
    edit::apply(&mut project, edit).map_err(|e| e.to_string())?;
    lines.push(format!(
        "Placed on {} track(s){}",
        request.tracks.len(),
        match &args.pick {
            Some(pick) if args.relative => format!(", relative to {pick}"),
            _ => String::new(),
        }
    ));
    if args.dry_run {
        lines.push("Dry run: nothing saved".to_owned());
    } else {
        file::save(&args.project, &project).map_err(|e| e.to_string())?;
        lines.push(format!("Saved {}", args.project.display()));
    }
    Ok(lines)
}

#[cfg(test)]
mod tests;
