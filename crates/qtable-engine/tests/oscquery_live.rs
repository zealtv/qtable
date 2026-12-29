//! A live smoke of the OSCQuery import against a real receiver. Ignored by default: it needs a
//! server. Run it with
//!
//! ```sh
//! QTABLE_LIVE_URL=http://127.0.0.1:5552/ cargo test -p qtable-engine --test oscquery_live \
//!     -- --ignored --nocapture
//! ```
//!
//! It imports the server's tree into a scratch set and checks the import sent nothing (importing
//! is silent, 2026-12-08: every value the tree reports is as first fetched), then sends what the
//! import made through qtable's own output: every parameter under `QTABLE_LIVE_PREFIX` (default none: all) is set to
//! a value other than its current one, and the receiver is asked for that path's `?VALUE`
//! again. Then every event under the prefix is fired once. The receiver's side of an event is its
//! own business (read its logs); a parameter's is the `VALUE` it reports. Each parameter is
//! put back afterwards. `QTABLE_LIVE_SKIP` (default `/point`, a comma list of prefixes) leaves
//! addresses alone; `QTABLE_LIVE_SETTLE_MS` is how long to wait before reading a value back. `QTABLE_LIVE_PICK` imports one subtree, `QTABLE_LIVE_EVENTS=0` skips
//! the events. It prints one line per thing it did and one summary line.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

use qtable_engine::edit::{self, ProjectEdit};
use qtable_engine::engine::{Command, Engine};
use qtable_engine::model::*;
use qtable_engine::oscquery::{self, ImportRequest, ImportTrack, Json, Limits, fetch, json};

/// `?VALUE` of one path, as the server answers it.
fn get_value(host: &str, port: u16, path: &str) -> Result<Option<Vec<Json>>, String> {
    let mut stream = TcpStream::connect((host, port)).map_err(|e| e.to_string())?;
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .map_err(|e| e.to_string())?;
    write!(
        stream,
        "GET {path}?VALUE HTTP/1.1\r\nHost: {host}:{port}\r\nConnection: close\r\n\r\n"
    )
    .map_err(|e| e.to_string())?;
    let mut reply = String::new();
    stream
        .read_to_string(&mut reply)
        .map_err(|e| e.to_string())?;
    let (head, body) = reply.split_once("\r\n\r\n").ok_or("no head")?;
    let status = head.lines().next().unwrap_or("");
    if status.contains(" 204 ") {
        return Ok(None);
    }
    if !status.contains(" 200 ") {
        return Err(status.to_owned());
    }
    let parsed = json::parse(body, 8).map_err(|e| format!("{e:?}: {body}"))?;
    let value = parsed.get("VALUE").ok_or("no VALUE key")?;
    Ok(value.as_array().map(<[Json]>::to_vec))
}

/// Every `VALUE` in a tree text, by `FULL_PATH`.
fn tree_values(text: &str) -> BTreeMap<String, Vec<Json>> {
    fn walk(node: &Json, out: &mut BTreeMap<String, Vec<Json>>) {
        if let (Some(path), Some(value)) = (
            node.get("FULL_PATH").and_then(Json::as_str),
            node.get("VALUE").and_then(Json::as_array),
        ) {
            out.insert(path.to_owned(), value.to_vec());
        }
        for (_, child) in node
            .get("CONTENTS")
            .and_then(Json::as_object)
            .unwrap_or_default()
        {
            walk(child, out);
        }
    }
    let mut out = BTreeMap::new();
    walk(&json::parse(text, 64).unwrap(), &mut out);
    out
}

fn same(a: &[f64], b: &[f64]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-3)
}

/// Two `VALUE` arrays alike: numbers within a thousandth, anything else as the same JSON.
fn json_same(a: &[Json], b: &[Json]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|(x, y)| match (x.as_f64(), y.as_f64()) {
                (Some(x), Some(y)) => (x - y).abs() < 1e-3,
                _ => x.to_json_string() == y.to_json_string(),
            })
}

/// A `VALUE` as the numbers qtable stores: a number as itself, a bool as 0 or 1, a word as the
/// index of the option that sends it. Empty when it can't be read that way.
fn nums(fields: &[FieldDef], value: &[Json]) -> Vec<f64> {
    if fields.len() != value.len() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for (field, v) in fields.iter().zip(value) {
        let n = if let Some(n) = v.as_f64() {
            n
        } else if let Some(b) = v.as_bool() {
            f64::from(u8::from(b))
        } else if let Some(word) = v.as_str() {
            match field
                .options
                .iter()
                .position(|o| o.value == OscArgument::String(word.to_owned()))
            {
                Some(i) => i as f64,
                None => return Vec::new(),
            }
        } else {
            return Vec::new();
        };
        out.push(n);
    }
    out
}

/// The picks for a parameter's fields: a value inside each range that differs from `current`.
/// A value for each argument away from both the receiver's `current` value and the one qtable
/// `stored`: setting the stored value again sends nothing, and an import no longer makes the two
/// agree by sending it.
fn picks(fields: &[FieldDef], current: &[f64], stored: &[f64]) -> Vec<f64> {
    fields
        .iter()
        .enumerate()
        .map(|(i, field)| {
            let (lo, hi) = if field.options.is_empty() {
                let [lo, hi] = field.range.unwrap_or([0.0, 1.0]);
                (lo, hi)
            } else {
                (0.0, field.options.len() as f64 - 1.0)
            };
            let choose = |fraction: f64| {
                let v = lo + (hi - lo) * fraction;
                if field.value_type == FieldType::Float {
                    v
                } else {
                    v.round()
                }
            };
            let near = |a: f64, b: Option<&f64>| {
                b.is_some_and(|b| (a - b).abs() < 1e-3 * (hi - lo).max(1.0))
            };
            [0.25, 0.75, 0.5]
                .into_iter()
                .map(choose)
                .find(|pick| !near(*pick, current.get(i)) && !near(*pick, stored.get(i)))
                .unwrap_or_else(|| choose(0.25))
        })
        .collect()
}

#[test]
#[ignore = "needs a live OSCQuery server: set QTABLE_LIVE_URL"]
fn import_from_a_live_server_and_see_it_act() {
    let url = std::env::var("QTABLE_LIVE_URL").expect("set QTABLE_LIVE_URL");
    let prefix = std::env::var("QTABLE_LIVE_PREFIX").unwrap_or_default();
    let settle = Duration::from_millis(
        std::env::var("QTABLE_LIVE_SETTLE_MS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(300),
    );
    let skip: Vec<String> = std::env::var("QTABLE_LIVE_SKIP")
        .unwrap_or_else(|_| "/point".into())
        .split(',')
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect();
    let skipped = |address: &str| skip.iter().any(|s| address.starts_with(s.as_str()));
    let events_on = std::env::var("QTABLE_LIVE_EVENTS").map_or(true, |v| v != "0");

    let fetched = fetch(&url, &Limits::default()).expect("fetch");
    let mut project = Project::default();
    edit::apply(&mut project, ProjectEdit::AddTrack { name: "T".into() }).unwrap();
    let track = project.tracks[0].id;
    let plan = oscquery::plan(
        &project,
        &fetched,
        &ImportRequest {
            tracks: vec![ImportTrack::new(track)],
            pick: std::env::var("QTABLE_LIVE_PICK").ok(),
            ..ImportRequest::default()
        },
    )
    .expect("plan");
    let proposed = plan
        .mapping
        .output
        .clone()
        .expect("an Output from HOST_INFO");
    // The HTTP side is the URL's; the OSC side is what HOST_INFO named (often the same port).
    let (host, port) = {
        let authority = url
            .trim_start_matches("http://")
            .split('/')
            .next()
            .unwrap_or_default();
        let (h, p) = authority.rsplit_once(':').unwrap_or((authority, "80"));
        (h.to_owned(), p.parse::<u16>().expect("a port in the URL"))
    };
    println!(
        "OSC to {}:{}",
        proposed.destination.host, proposed.destination.port
    );
    println!(
        "import: {} parameter(s), {} event(s), {} left out, {} notice(s); Output {host}:{port}",
        plan.mapping.definition.parameters.len(),
        plan.mapping.definition.events.len(),
        plan.mapping.skipped.len(),
        plan.mapping.notices.len(),
    );
    let baseline = tree_values(&fetched.tree_text);
    let mut engine = Engine::new(project).unwrap();
    engine.execute(Command::Edit(plan.edit)).unwrap();
    // Until 2026-12-08 the import's first output frame sent every seeded value (388 datagrams to
    // bopOS). It sends nothing now: the receiver's values should be as first fetched.
    std::thread::sleep(settle);
    let imported = tree_values(&fetch(&url, &Limits::default()).expect("refetch").tree_text);
    let moved_by_import: Vec<_> = baseline
        .iter()
        .filter(|(path, value)| imported.get(*path).is_none_or(|a| !json_same(a, value)))
        .map(|(path, _)| path.clone())
        .collect();
    println!(
        "after the import: {} of {} values as first fetched{}",
        baseline.len() - moved_by_import.len(),
        baseline.len(),
        if moved_by_import.is_empty() {
            String::new()
        } else {
            format!("; differing (the import, or the receiver itself): {moved_by_import:#?}")
        }
    );
    let project = engine.project().clone();
    let device = project.track(track).unwrap().devices.last().unwrap().id;
    let view = project.surface_view(device).unwrap();

    // The tree's address is where the receiver publishes it; the entry's path is that address.
    let (mut set, mut moved, mut no_value, mut stuck, mut put_back) = (0, 0, 0, 0, 0);
    for parameter in view.parameters() {
        let address = parameter.path.text().to_owned();
        if !address.starts_with(&prefix) || skipped(&address) {
            continue;
        }
        let reference = ParameterRef {
            track,
            device: DeviceRef::Chain(device),
            key: ParameterKey(parameter.key.0.clone()),
        };
        let before = match get_value(&host, port, &address) {
            Ok(v) => v,
            Err(e) => {
                println!("PARAM {address}: GET before failed: {e}");
                continue;
            }
        };
        let before_n = before.as_deref().map(|b| nums(&parameter.fields, b));
        let stored: Vec<f64> = project
            .parameter(&reference)
            .map(|p| p.fields.iter().map(|f| f.value).collect())
            .unwrap_or_default();
        let chosen = picks(
            &parameter.fields,
            before_n.as_deref().unwrap_or_default(),
            &stored,
        );
        let values: Vec<_> = parameter
            .fields
            .iter()
            .zip(chosen)
            .map(|(f, v)| (f.key.clone(), v))
            .collect();
        if values.iter().any(|(_, v)| !v.is_finite()) {
            println!("PARAM {address}: no finite pick");
            continue;
        }
        engine
            .execute(Command::Edit(ProjectEdit::SetParameter {
                target: reference.clone(),
                values: values.clone(),
            }))
            .unwrap();
        set += 1;
        std::thread::sleep(settle);
        let after = get_value(&host, port, &address);
        let want: Vec<f64> = values.iter().map(|(_, v)| *v).collect();
        let shown = |v: &[Json]| {
            v.iter()
                .map(Json::to_json_string)
                .collect::<Vec<_>>()
                .join(" ")
        };
        let after_n = after
            .as_ref()
            .ok()
            .and_then(Option::as_deref)
            .map(|a| nums(&parameter.fields, a));
        match (&before, &after) {
            (None, _) => {
                no_value += 1;
                println!(
                    "PARAM {address}: sent {want:?}; the receiver reports no VALUE ({:?})",
                    after.as_ref().ok().and_then(Option::as_deref).map(shown)
                );
            }
            (Some(b), Ok(Some(got))) if after_n.as_deref().is_some_and(|n| same(n, &want)) => {
                moved += 1;
                println!(
                    "PARAM {address}: {} -> {} as sent {want:?}",
                    shown(b),
                    shown(got)
                );
            }
            (Some(b), _) => {
                stuck += 1;
                println!(
                    "PARAM {address}: sent {want:?}; VALUE {} -> {:?}",
                    shown(b),
                    after.as_ref().ok().and_then(Option::as_deref).map(shown)
                );
            }
        }
        // Put it back where the receiver had it.
        if let Some(original) = &before_n
            && original.len() == values.len()
        {
            let back: Vec<_> = values
                .iter()
                .zip(original)
                .map(|((k, _), o)| (k.clone(), *o))
                .collect();
            engine
                .execute(Command::Edit(ProjectEdit::SetParameter {
                    target: reference,
                    values: back,
                }))
                .unwrap();
            std::thread::sleep(settle);
            if get_value(&host, port, &address)
                .ok()
                .flatten()
                .is_some_and(|g| json_same(&g, before.as_deref().unwrap()))
            {
                put_back += 1;
            } else {
                println!("PARAM {address}: NOT put back to {original:?}");
            }
        }
    }
    println!(
        "parameters: {set} set; {moved} moved to the value sent, {stuck} did not, {no_value} have no VALUE to read; {put_back} put back"
    );

    if events_on {
        let mut fired = 0;
        for event in view.events() {
            if !event.path.text().starts_with(&prefix) || skipped(event.path.text()) {
                continue;
            }
            engine
                .execute(Command::FireEvent {
                    track,
                    event: EventRef {
                        device,
                        key: event.key.clone(),
                    },
                })
                .unwrap();
            fired += 1;
            let types: String = event
                .fields
                .iter()
                .map(|f| match f.value_type {
                    FieldType::Float => 'f',
                    FieldType::Int => 'i',
                    FieldType::Bool => 'b',
                    FieldType::String => 's',
                    FieldType::Colour => 'r',
                })
                .collect();
            println!("EVENT {} [{types}] fired", event.path.text());
            std::thread::sleep(Duration::from_millis(5));
        }
        println!("events: {fired} fired");
    }

    // What the events did to the receiver's own values, before they are put back.
    if events_on {
        std::thread::sleep(Duration::from_millis(300));
        let during = tree_values(&fetch(&url, &Limits::default()).expect("refetch").tree_text);
        for (path, value) in &baseline {
            if path.starts_with(&prefix) && !during.get(path).is_some_and(|d| json_same(d, value)) {
                println!(
                    "AFTER EVENTS {path}: VALUE {} -> {:?}",
                    value
                        .iter()
                        .map(Json::to_json_string)
                        .collect::<Vec<_>>()
                        .join(" "),
                    during.get(path).map(|d| d
                        .iter()
                        .map(Json::to_json_string)
                        .collect::<Vec<_>>()
                        .join(" "))
                );
            }
        }
    }

    // Whatever the events did (a fade, an LFO), put every parameter back where the tree first
    // showed it, then compare the whole tree's values with the first fetch.
    for parameter in view.parameters() {
        let address = parameter.path.text();
        let Some(original_json) = baseline.get(address) else {
            continue;
        };
        let original = nums(&parameter.fields, original_json);
        if get_value(&host, port, address)
            .ok()
            .flatten()
            .is_some_and(|g| json_same(&g, original_json))
            || original.len() != parameter.fields.len()
        {
            continue;
        }
        let back: Vec<_> = parameter
            .fields
            .iter()
            .zip(&original)
            .map(|(f, o)| (f.key.clone(), *o))
            .collect();
        // The engine sends only a change from the value it stores, and an event may have moved
        // the receiver without it knowing: step off the stored value first, then onto the target.
        let target = ParameterRef {
            track,
            device: DeviceRef::Chain(device),
            key: ParameterKey(parameter.key.0.clone()),
        };
        let off: Vec<_> = back
            .iter()
            .zip(&parameter.fields)
            .map(|((k, v), f)| {
                let [lo, hi] = if f.options.is_empty() {
                    f.range.unwrap_or([0.0, 1.0])
                } else {
                    [0.0, f.options.len() as f64 - 1.0]
                };
                (
                    k.clone(),
                    if (v - lo).abs() < (hi - v).abs() {
                        hi
                    } else {
                        lo
                    },
                )
            })
            .collect();
        for values in [off, back] {
            engine
                .execute(Command::Edit(ProjectEdit::SetParameter {
                    target: target.clone(),
                    values,
                }))
                .unwrap();
            std::thread::sleep(settle);
        }
    }
    let after = fetch(&url, &Limits::default()).expect("refetch");
    let after = tree_values(&after.tree_text);
    let differing: Vec<_> = baseline
        .iter()
        .filter(|(path, value)| after.get(*path).is_none_or(|a| !json_same(a, value)))
        .map(|(path, _)| path.clone())
        .collect();
    println!(
        "tree values after the run: {} of {} as first fetched{}",
        baseline.len() - differing.len(),
        baseline.len(),
        if differing.is_empty() {
            String::new()
        } else {
            format!("; differing: {differing:#?}")
        }
    );
}

/// A picked subtree used as a template: one definition shared by several tracks, each with its
/// own Target Path. Set one parameter on each track and see the receiver's value at the address
/// the track resolves to move, and the other tracks' not.
/// `QTABLE_LIVE_PICK=/0 QTABLE_LIVE_TEMPLATE_PATHS=/3,/4` makes `/0/...` entries drive `/3/...`
/// and `/4/...`.
#[test]
#[ignore = "needs a live OSCQuery server: set QTABLE_LIVE_URL, QTABLE_LIVE_PICK, QTABLE_LIVE_TEMPLATE_PATHS"]
fn a_template_import_from_a_live_server_reaches_each_surface() {
    let url = std::env::var("QTABLE_LIVE_URL").expect("set QTABLE_LIVE_URL");
    let pick = std::env::var("QTABLE_LIVE_PICK").expect("set QTABLE_LIVE_PICK");
    let paths =
        std::env::var("QTABLE_LIVE_TEMPLATE_PATHS").expect("set QTABLE_LIVE_TEMPLATE_PATHS");
    let paths: Vec<&str> = paths.split(',').collect();
    let authority = url.trim_start_matches("http://").split('/').next().unwrap();
    let (host, port) = authority.rsplit_once(':').unwrap();
    let port: u16 = port.parse().unwrap();

    let fetched = fetch(&url, &Limits::default()).expect("fetch");
    let mut project = Project::default();
    for n in 0..paths.len() {
        edit::apply(
            &mut project,
            ProjectEdit::AddTrack {
                name: format!("T{n}"),
            },
        )
        .unwrap();
    }
    let tracks: Vec<TrackId> = project.tracks.iter().map(|t| t.id).collect();
    let plan = oscquery::plan(
        &project,
        &fetched,
        &ImportRequest {
            tracks: tracks
                .iter()
                .zip(&paths)
                .map(|(t, p)| ImportTrack {
                    path: Some((*p).to_owned()),
                    ..ImportTrack::new(*t)
                })
                .collect(),
            pick: Some(pick.clone()),
            relative: true,
            ..ImportRequest::default()
        },
    )
    .expect("plan");
    println!(
        "template {pick}: {} parameter(s), {} event(s)",
        plan.mapping.definition.parameters.len(),
        plan.mapping.definition.events.len()
    );
    let mut engine = Engine::new(project).unwrap();
    engine.execute(Command::Edit(plan.edit)).unwrap();
    let project = engine.project().clone();
    let output = project.outputs.last().unwrap().id;
    let mut ok = 0;
    for track in &tracks {
        let device = project.track(*track).unwrap().devices.last().unwrap().id;
        let view = project.surface_view(device).unwrap();
        for parameter in view.parameters().iter().filter(|p| p.fields.len() == 1) {
            let reference = ParameterRef {
                track: *track,
                device: DeviceRef::Chain(device),
                key: ParameterKey(parameter.key.0.clone()),
            };
            let address = project.parameter_address(&reference, output).unwrap();
            let Ok(Some(before)) = get_value(host, port, &address) else {
                println!("PARAM {address}: no VALUE to read");
                continue;
            };
            let field = &parameter.fields[0];
            let before = nums(&parameter.fields, &before);
            // Each track's stored value is the picked target's seed, not its own receiver's:
            // keep away from both, or the set changes nothing and sends nothing.
            let stored = project.parameter(&reference).unwrap().fields[0].value;
            let pick_value = picks(&parameter.fields, &before, &[stored])[0];
            engine
                .execute(Command::Edit(ProjectEdit::SetParameter {
                    target: reference.clone(),
                    values: vec![(field.key.clone(), pick_value)],
                }))
                .unwrap();
            std::thread::sleep(Duration::from_millis(300));
            let after = get_value(host, port, &address)
                .ok()
                .flatten()
                .unwrap_or_default();
            let moved = same(&nums(&parameter.fields, &after), &[pick_value]);
            let after: Vec<String> = after.iter().map(Json::to_json_string).collect();
            println!(
                "PARAM {address} (track {}): {before:?} -> {after:?}; {}",
                track.0,
                if moved { "moved" } else { "DID NOT MOVE" }
            );
            ok += usize::from(moved);
            engine
                .execute(Command::Edit(ProjectEdit::SetParameter {
                    target: reference,
                    values: vec![(field.key.clone(), before[0])],
                }))
                .unwrap();
            std::thread::sleep(Duration::from_millis(300));
        }
    }
    println!("template: {ok} parameter(s) moved at the address their track resolves to");
}
