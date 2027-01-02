//! Architecture guards: dependencies point inwards. The engine drives the scheduler, never the
//! reverse, so `scheduler` imports nothing from `engine`; and the scheduler and the engine import
//! the generator contract and the script contract, never the reverse, so `generator` and `script` name
//! neither.

use std::fs;
use std::path::{Path, PathBuf};

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).expect("read source directory") {
        let path = entry.expect("directory entry").path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
}

/// True when `line` names the `module` module as a path segment (`crate::engine`,
/// `super::engine`, `engine::Foo`, `crate::{engine, ..}`), not a word that contains it.
fn names_module(line: &str, module: &str) -> bool {
    let code = line.split("//").next().unwrap_or("");
    let bytes = code.as_bytes();
    let mut from = 0;
    while let Some(found) = code[from..].find(module) {
        let start = from + found;
        let end = start + module.len();
        let before = start.checked_sub(1).map(|i| bytes[i]);
        let after = bytes.get(end).copied();
        let ident = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
        let word = !before.is_some_and(ident) && !after.is_some_and(ident);
        let path_use = code[end..].starts_with("::") || code[..start].trim_end().ends_with("::");
        let in_use_list = code.trim_start().starts_with("use ") || code.contains("crate::{");
        if word && (path_use || in_use_list) {
            return true;
        }
        from = end;
    }
    false
}

/// Every line of the sources under `src/<dir>` that names one of `modules`.
fn offences(dir: &str, modules: &[&str]) -> Vec<String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join(dir);
    let mut files = Vec::new();
    rust_files(&root, &mut files);
    files.sort();
    assert!(!files.is_empty(), "found no sources under {root:?}");
    let mut offences = Vec::new();
    for file in &files {
        let text = fs::read_to_string(file).expect("read source");
        for (number, line) in text.lines().enumerate() {
            if modules.iter().any(|module| names_module(line, module)) {
                offences.push(format!(
                    "{}:{}: {}",
                    file.display(),
                    number + 1,
                    line.trim()
                ));
            }
        }
    }
    offences
}

#[test]
fn scheduler_imports_nothing_from_engine() {
    let offences = offences("scheduler", &["engine"]);
    assert!(
        offences.is_empty(),
        "scheduler must not depend on engine; move shared types to a module both import:\n{}",
        offences.join("\n")
    );
}

#[test]
fn generator_names_neither_scheduler_nor_engine() {
    let offences = offences("generator", &["scheduler", "engine"]);
    assert!(
        offences.is_empty(),
        "the generator contract must not depend on the scheduler or the engine; they import it:\n{}",
        offences.join("\n")
    );
}

#[test]
fn script_names_neither_scheduler_nor_engine() {
    let offences = offences("script", &["scheduler", "engine"]);
    assert!(
        offences.is_empty(),
        "the script contract must not depend on the scheduler or the engine; they import it:\n{}",
        offences.join("\n")
    );
}

#[test]
fn guard_recognises_engine_paths() {
    assert!(names_engine("    context: crate::engine::Submission,"));
    assert!(names_engine("use super::engine::Gesture;"));
    assert!(names_engine("use crate::{engine, model};"));
    assert!(!names_engine("    // crate::engine is not imported"));
    assert!(!names_engine("let reengine = engine_count;"));
    assert!(!names_engine("use crate::ingress::Submission;"));
}

#[test]
fn guard_recognises_scheduler_paths() {
    assert!(names_module("use crate::scheduler::Streams;", "scheduler"));
    assert!(names_module("use crate::{model, scheduler};", "scheduler"));
    assert!(!names_module(
        "/// the scheduler stamps blocks",
        "scheduler"
    ));
    assert!(!names_module("let scheduler_count = 1;", "scheduler"));
}

fn names_engine(line: &str) -> bool {
    names_module(line, "engine")
}
