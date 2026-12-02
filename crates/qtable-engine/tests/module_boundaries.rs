//! Architecture guard: dependencies point inwards, so `scheduler` imports nothing from `engine`.
//! The engine drives the scheduler, never the reverse.

use std::fs;
use std::path::{Path, PathBuf};

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).expect("read scheduler source directory") {
        let path = entry.expect("directory entry").path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
}

/// True when `line` names the `engine` module as a path segment (`crate::engine`,
/// `super::engine`, `engine::Foo`, `crate::{engine, ..}`), not a word that contains it.
fn names_engine_module(line: &str) -> bool {
    let code = line.split("//").next().unwrap_or("");
    let bytes = code.as_bytes();
    let mut from = 0;
    while let Some(found) = code[from..].find("engine") {
        let start = from + found;
        let end = start + "engine".len();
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

#[test]
fn scheduler_imports_nothing_from_engine() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/scheduler");
    let mut files = Vec::new();
    rust_files(&root, &mut files);
    files.sort();
    assert!(
        !files.is_empty(),
        "found no scheduler sources under {root:?}"
    );
    let mut offences = Vec::new();
    for file in &files {
        let text = fs::read_to_string(file).expect("read scheduler source");
        for (number, line) in text.lines().enumerate() {
            if names_engine_module(line) {
                offences.push(format!(
                    "{}:{}: {}",
                    file.display(),
                    number + 1,
                    line.trim()
                ));
            }
        }
    }
    assert!(
        offences.is_empty(),
        "scheduler must not depend on engine; move shared types to a module both import:\n{}",
        offences.join("\n")
    );
}

#[test]
fn guard_recognises_engine_paths() {
    assert!(names_engine_module(
        "    context: crate::engine::Submission,"
    ));
    assert!(names_engine_module("use super::engine::Gesture;"));
    assert!(names_engine_module("use crate::{engine, model};"));
    assert!(!names_engine_module("    // crate::engine is not imported"));
    assert!(!names_engine_module("let reengine = engine_count;"));
    assert!(!names_engine_module("use crate::ingress::Submission;"));
}
