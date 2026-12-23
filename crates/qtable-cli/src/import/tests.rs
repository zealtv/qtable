//! The import command: its words, and a whole run against a small stand-in receiver that
//! serves a fixture over HTTP on 127.0.0.1 (nothing real is asked, nothing sends OSC).
use super::*;
use qtable_engine::edit::ProjectEdit;
use qtable_engine::model::Project;
use qtable_engine::oscquery::json;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::Path;

fn words(line: &str) -> Vec<String> {
    line.split_whitespace().map(str::to_owned).collect()
}

#[test]
fn the_words_after_import_parse_or_say_what_is_missing() {
    let parsed = parse_import_args(&words(
        "set.ron http://127.0.0.1:9/ --track Strings=/strings --track 2=/brass --pick /strings \
         --relative --output none --dry-run",
    ))
    .unwrap();
    assert_eq!(parsed.project, PathBuf::from("set.ron"));
    assert_eq!(parsed.url, "http://127.0.0.1:9/");
    assert_eq!(
        parsed.tracks,
        [
            (Selector::Name("Strings".into()), Some("/strings".into())),
            (Selector::Index(2), Some("/brass".into())),
        ]
    );
    assert_eq!(parsed.pick.as_deref(), Some("/strings"));
    assert!(parsed.relative && parsed.dry_run);
    assert_eq!(parsed.output, OutputArg::None);

    let defaults = parse_import_args(&words("set.ron http://h/ --track 1")).unwrap();
    assert_eq!(defaults.tracks, [(Selector::Index(1), None)]);
    assert!(!defaults.relative && !defaults.dry_run);
    assert_eq!(defaults.variable, None);
    // The older word means the same.
    let line = "set.ron http://h/ --pick /seat/3 --variable seat --track 1";
    let relative = parse_import_args(&words(&format!("{line} --relative"))).unwrap();
    assert_eq!(relative.variable.as_deref(), Some("seat"));
    assert_eq!(
        parse_import_args(&words(&format!("{line} --template"))).unwrap(),
        relative
    );
    assert_eq!(defaults.output, OutputArg::New);
    assert_eq!(
        parse_import_args(&words("set.ron http://h/ --track 1 --output Stage"))
            .unwrap()
            .output,
        OutputArg::Named("Stage".into())
    );

    let error = |line: &str| parse_import_args(&words(line)).unwrap_err();
    assert!(error("set.ron --track 1").contains("a project file and a URL"));
    assert!(error("set.ron http://h/").contains("--track"));
    assert!(error("set.ron http://h/ --track 1 --template").contains("--pick"));
    assert!(error("set.ron http://h/ --track 1 --relative").contains("--pick"));
    assert!(error(line).contains("--variable needs --relative"));
    for tracks in ["--track 2", "--track 2=/seat/2"] {
        assert!(error(&format!("{line} --relative {tracks}")).contains("a single --track"));
    }
    assert!(
        error("set.ron http://h/ --pick /a/1 --relative --variable a --track 1=/a/2")
            .contains("a single --track")
    );
    assert!(error("set.ron http://h/ --track 1 --bogus").contains("--bogus"));
    assert!(error("set.ron http://h/ --track").contains("needs a value"));
    assert!(error("set.ron http://h/ --track 0").contains("start at 1"));
}

#[test]
fn form_names_a_path_and_a_type_split_at_the_last_colon() {
    let parsed = parse_import_args(&words(
        "set.ron http://h/ --track 1 --form /p/x:ff --form /p/x: --form /a:b/c:i",
    ))
    .unwrap();
    let form = |path: &str, form: &str| FormChoice {
        full_path: path.into(),
        form: form.into(),
    };
    assert_eq!(
        parsed.forms,
        [form("/p/x", "ff"), form("/p/x", ""), form("/a:b/c", "i")]
    );
    let error = parse_import_args(&words("set.ron http://h/ --track 1 --form /p/x")).unwrap_err();
    assert!(error.contains("<path>:<type>"), "{error}");
}

/// Answer `GET /` with the fixture's tree and `GET /?HOST_INFO` with its host info, until the
/// test ends. Returns the URL.
fn serve_fixture(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../qtable-engine/tests/fixtures/oscquery")
        .join(format!("{name}.json"));
    let case = json::parse(&std::fs::read_to_string(path).unwrap(), 64).unwrap();
    let tree = case.get("tree").unwrap().to_json_string();
    let host_info = case.get("host_info").unwrap().to_json_string();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let (tree, host_info) = (tree.clone(), host_info.clone());
            std::thread::spawn(move || {
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                loop {
                    let mut header = String::new();
                    reader.read_line(&mut header).unwrap();
                    if header.trim().is_empty() {
                        break;
                    }
                }
                let body = if line.contains("HOST_INFO") {
                    &host_info
                } else {
                    &tree
                };
                let mut stream = stream;
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            });
        }
    });
    url
}

fn set_file(tag: &str) -> PathBuf {
    let mut project = Project::default();
    for name in ["Strings", "Brass", "Other"] {
        edit::apply(&mut project, ProjectEdit::AddTrack { name: name.into() }).unwrap();
    }
    let path = std::env::temp_dir().join(format!(
        "qtable-cli-import-{tag}-{}.ron",
        std::process::id()
    ));
    file::save(&path, &project).unwrap();
    path
}

#[test]
fn an_import_reads_the_receiver_adds_it_in_one_edit_and_saves_the_set() {
    let url = serve_fixture("import/bopos-like");
    let path = set_file("run");
    let args = parse_import_args(&[
        path.display().to_string(),
        url.clone(),
        "--track".into(),
        "Strings=/strings".into(),
        "--track".into(),
        "2=/brass".into(),
        "--pick".into(),
        "/strings".into(),
        "--template".into(),
    ])
    .unwrap();
    let lines = run_import(&args).unwrap();
    let said = lines.join("\n");
    assert!(said.contains("2 parameter(s), 1 event(s)"), "{said}");
    assert!(
        said.contains(r#"New Output "bopOS": 127.0.0.1:9000"#),
        "{said}"
    );
    assert!(
        said.contains("Placed on 2 track(s), relative to /strings"),
        "{said}"
    );
    assert!(said.contains("Saved"), "{said}");

    let saved = file::load(&path).unwrap();
    assert_eq!(saved.definitions.len(), 1);
    let definition = saved.definitions.iter().next().unwrap();
    assert_eq!(saved.users_of(definition.id).len(), 2);
    let source = definition.source.as_ref().unwrap();
    assert_eq!(source.mount.as_str(), "/strings");
    let snapshot = source.snapshot.as_ref().unwrap();
    assert_eq!(
        (snapshot.url.as_str(), snapshot.pick.as_str()),
        (url.as_str(), "/strings")
    );
    assert!(snapshot.fetched_at.is_some());
    assert_eq!(saved.outputs.len(), 1);
    let brass = &saved.tracks[1];
    let surface = brass.devices.last().unwrap();
    assert_eq!(
        saved.surface_view(surface.id).unwrap().path().as_str(),
        "/brass"
    );
    // The track nobody chose is as it was.
    assert!(saved.tracks[2].devices.is_empty());
    let _ = std::fs::remove_file(path);
}

#[test]
fn a_relative_import_with_a_variable_saves_one_surface_that_reaches_the_like_siblings() {
    let url = serve_fixture("import/bopos-like");
    let path = set_file("variable");
    let run = |pick: &str, name: &str| {
        let mut words = words(&format!(
            "{url} --track Strings --relative --pick {pick} --variable {name}"
        ));
        words.insert(0, path.display().to_string());
        run_import(&parse_import_args(&words).unwrap()).map(|lines| lines.join("\n"))
    };
    let before = std::fs::read(&path).unwrap();
    let error = run("/brass", "Part").unwrap_err();
    assert!(error.contains("lower-case letters"), "{error}");
    let error = run("/brass/p", "part").unwrap_err();
    assert!(error.contains("no sibling is shaped like /brass/p"));
    assert_eq!(std::fs::read(&path).unwrap(), before);

    let said = run("/brass", "part").unwrap();
    assert!(
        said.contains("Target Path /{part}: part = strings, brass, all, starting on brass"),
        "{said}"
    );
    assert!(!said.contains("unlike"), "{said}");
    let saved = file::load(&path).unwrap();
    let surface = saved.tracks[0].devices.last().unwrap();
    let view = saved.surface_view(surface.id).unwrap();
    assert_eq!(view.path().as_str(), "/{part}");
    assert_eq!(view.variables()[0].current().text(), "brass");
    let _ = std::fs::remove_file(path);
}

#[test]
fn the_report_names_the_unlike_siblings_and_says_why_there_is_no_variable() {
    let mut found = ImportVariable {
        variable: Err(qtable_engine::model::ModelError("too many".into())),
        unlike: Vec::new(),
    };
    let said = |found: &ImportVariable| {
        let mut lines = Vec::new();
        report_variable(found, "/seat/3", &mut lines);
        lines
    };
    let none = "No variable, Target Path /seat/3: too many";
    assert_eq!(said(&found), [none]);
    found.unlike = ["/seat/a", "/seat/b"].map(String::from).to_vec();
    assert_eq!(
        said(&found),
        [none, "  unlike siblings left out: 2: /seat/a, /seat/b"]
    );
}

#[test]
fn a_dry_run_and_a_refused_import_leave_the_file_alone() {
    let url = serve_fixture("import/bopos-like");
    let path = set_file("dry");
    let before = std::fs::read(&path).unwrap();
    let mut args = parse_import_args(&[
        path.display().to_string(),
        url.clone(),
        "--track".into(),
        "Strings".into(),
    ])
    .unwrap();
    args.dry_run = true;
    let lines = run_import(&args).unwrap();
    assert!(lines.last().unwrap().contains("nothing saved"), "{lines:?}");
    assert_eq!(std::fs::read(&path).unwrap(), before);

    // An unknown track, an unknown Output and an unreachable receiver each say so, and save nothing.
    args.dry_run = false;
    let fails = |edit: &dyn Fn(&mut ImportArgs), expect: &str| {
        let mut args = parse_import_args(&[
            path.display().to_string(),
            url.clone(),
            "--track".into(),
            "Strings".into(),
        ])
        .unwrap();
        edit(&mut args);
        let error = run_import(&args).unwrap_err();
        assert!(error.contains(expect), "{error}");
        assert_eq!(std::fs::read(&path).unwrap(), before);
    };
    fails(
        &|a| a.tracks[0].0 = Selector::Name("Nobody".into()),
        "unknown track",
    );
    fails(
        &|a| a.output = OutputArg::Named("Stage".into()),
        "unknown output",
    );
    fails(&|a| a.pick = Some("/nowhere".into()), "no node at /nowhere");
    fails(&|a| a.url = "http://127.0.0.1:1/".into(), "the tree");
    let _ = std::fs::remove_file(path);
}

#[test]
fn an_import_takes_each_nodes_own_form_and_the_overloads_named_with_form() {
    let url = serve_fixture("import/bopos-all");
    let path = set_file("forms");
    let run = |extra: &[&str]| {
        let mut words = vec![path.display().to_string(), url.clone(), "--track".into()];
        words.push("Strings".into());
        words.push("--dry-run".into());
        words.extend(extra.iter().map(|w| w.to_string()));
        run_import(&parse_import_args(&words).unwrap())
            .unwrap()
            .join("\n")
    };
    let said = run(&[]);
    assert!(
        said.contains("7 parameter(s), 8 event(s), 0 left out"),
        "{said}"
    );
    assert!(
        said.contains(
            "overloads not imported (--form <path>:<type> adds one): 28: /all/trig/gain:ff, \
             /all/trig/gain:fff, /all/trig/gain:s, …"
        ),
        "{said}"
    );
    let said = run(&["--form", "/all/tilt/gain:ssfff", "--form", "/all/nowhere:f"]);
    assert!(said.contains("7 parameter(s), 9 event(s)"), "{said}");
    assert!(said.contains("27: /all/trig/gain:ff"), "{said}");
    assert!(
        said.contains("notice (form_unmatched): /all/nowhere"),
        "{said}"
    );
    let _ = std::fs::remove_file(path);
}
