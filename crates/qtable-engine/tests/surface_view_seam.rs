//! The Surface seam stays a seam: app code reaches "the Surface on this device" through
//! `SurfaceView` (`Device::surface_view`, `Track::surfaces`, `Project::surface_view`), never by
//! `.surface()`, `.surface_mut()` or a `DeviceKind::Surface` pattern, so the split of a Surface into
//! definition and instance stays out of their way. Tests and fixtures may read the stored shape
//! directly; the view module and
//! the few places that must name the kind are listed with their reason.
use std::{fs, path::Path};

/// Files that may name the kind or the raw accessors, and why.
const EXCEPTIONS: &[(&str, &str)] = &[
    (
        "qtable-engine/src/model/surface/view.rs",
        "the view's own module",
    ),
    (
        "qtable-engine/src/model/device.rs",
        "DeviceKind's own exhaustive matches (capabilities, names, parameters) and NewDevice's constructor",
    ),
    (
        "qtable-engine/src/generator/mod.rs",
        "the exhaustive match on device kinds that generate",
    ),
    (
        "qtable-engine/src/model/surface/definition.rs",
        "the registry re-points a copied Surface at the definition it adopts for it",
    ),
    (
        "qtable-engine/src/file/v24.rs",
        "the frozen reader's copy of the device kinds format 24 holds, carried into the live kind",
    ),
    (
        "qtable-engine/src/file/v25.rs",
        "the frozen reader's copy of the device kinds format 25 holds, carried into the live kind",
    ),
    (
        "qtable-engine/src/file/v26.rs",
        "the frozen reader's copy of the device kinds format 26 holds, carried into the live kind",
    ),
    (
        "qtable-engine/src/file/v27.rs",
        "the frozen reader's copy of the device kinds format 27 holds, carried into the live kind",
    ),
    (
        "qtable-engine/src/file/v28.rs",
        "the frozen reader's copy of the device kinds format 28 holds, carried into the live kind",
    ),
    (
        "qtable-engine/src/file/v29.rs",
        "the frozen reader's copy of the device kinds format 29 holds, carried into the live kind",
    ),
    (
        "qtable-engine/src/file/v31.rs",
        "the frozen reader's copy of the device kinds format 31 holds, carried into the live kind",
    ),
    (
        "qtable-engine/src/file/v32.rs",
        "the frozen reader's copy of the device kinds format 32 holds, carried into the live kind",
    ),
    (
        "qtable-engine/src/file/v33.rs",
        "the frozen reader's copy of the device kinds format 33 holds, carried into the live kind",
    ),
];

fn rust_files(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// A test file by name or place: `tests.rs`, `*_tests.rs`, anything under a `tests` directory.
fn is_test_file(relative: &str) -> bool {
    relative.ends_with("/tests.rs")
        || relative.ends_with("_tests.rs")
        || relative.contains("/tests/")
        || relative.contains("/examples/")
        || relative.contains("/benches/")
}

/// Files that a `#[cfg(test)] mod name;` declaration pulls in: test-only modules that sit beside
/// their parent rather than inline, such as a test simulator or fixture builder.
fn declared_test_modules(
    files: &[std::path::PathBuf],
) -> std::collections::HashSet<std::path::PathBuf> {
    let mut found = std::collections::HashSet::new();
    for file in files {
        let Ok(text) = fs::read_to_string(file) else {
            continue;
        };
        let lines: Vec<_> = text.lines().map(str::trim).collect();
        let stem = file.file_stem().unwrap().to_string_lossy().into_owned();
        let own_dir = if matches!(stem.as_str(), "mod" | "lib" | "main") {
            file.parent().unwrap().to_path_buf()
        } else {
            file.parent().unwrap().join(&stem)
        };
        for pair in lines.windows(2) {
            if pair[0] != "#[cfg(test)]" {
                continue;
            }
            let declared = pair[1]
                .trim_start_matches("pub(crate) ")
                .trim_start_matches("pub(super) ")
                .trim_start_matches("pub ")
                .strip_prefix("mod ")
                .and_then(|rest| rest.strip_suffix(';'));
            if let Some(name) = declared {
                found.insert(own_dir.join(format!("{name}.rs")));
                found.insert(own_dir.join(name).join("mod.rs"));
            }
        }
    }
    found
}

/// The lines of a file that run in the app: it stops at an inline `#[cfg(test)] mod`, and skips any
/// other `#[cfg(test)]` item (a helper `fn`, an `impl`, a `use`) by its braces.
fn app_lines(text: &str) -> Vec<(usize, &str)> {
    let lines: Vec<_> = text.lines().collect();
    let mut kept = Vec::new();
    let mut at = 0;
    while at < lines.len() {
        if lines[at].trim_start().starts_with("#[cfg(test)]") {
            let mut item = at + 1;
            while lines
                .get(item)
                .is_some_and(|l| l.trim_start().starts_with("#["))
            {
                item += 1;
            }
            let Some(first) = lines.get(item) else { break };
            let first = first.trim_start();
            let declaration = ["pub(crate) ", "pub(super) ", "pub "]
                .iter()
                .fold(first, |l, prefix| l.trim_start_matches(prefix));
            if declaration.starts_with("mod ") && declaration.ends_with('{') {
                break;
            }
            // Skip the gated item: to its closing brace, or to its `;`.
            let mut depth = 0i32;
            let mut opened = false;
            while item < lines.len() {
                let code = lines[item].split("//").next().unwrap_or("");
                for c in code.chars() {
                    match c {
                        '{' => {
                            depth += 1;
                            opened = true;
                        }
                        '}' => depth -= 1,
                        _ => {}
                    }
                }
                item += 1;
                if (opened && depth <= 0) || (!opened && code.trim_end().ends_with(';')) {
                    break;
                }
            }
            at = item;
            continue;
        }
        kept.push((at, lines[at]));
        at += 1;
    }
    kept
}

fn uses_raw_surface(line: &str) -> bool {
    let code = line.split("//").next().unwrap_or("");
    let method = |name: &str| {
        code.match_indices(name)
            .any(|(at, _)| !code[..at].ends_with("self"))
    };
    method(".surface()") || method(".surface_mut()") || code.contains("DeviceKind::Surface")
}

#[test]
fn app_code_reaches_a_surface_through_the_view() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut files = Vec::new();
    rust_files(crates, &mut files);
    let test_modules = declared_test_modules(&files);
    let mut found = Vec::new();
    for path in files {
        if test_modules.contains(&path) {
            continue;
        }
        let relative = path
            .strip_prefix(crates)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        if relative.contains("/surface/") && !relative.contains("/src/") {
            continue;
        }
        if is_test_file(&relative) || EXCEPTIONS.iter().any(|(file, _)| *file == relative) {
            continue;
        }
        let text = fs::read_to_string(&path).unwrap();
        for (number, line) in app_lines(&text) {
            if uses_raw_surface(line) {
                found.push(format!("{relative}:{}: {}", number + 1, line.trim()));
            }
        }
    }
    assert!(
        found.is_empty(),
        "reach the Surface through SurfaceView (Device::surface_view, Track::surfaces, \
         Project::surface_view):\n{}",
        found.join("\n")
    );
}

#[test]
fn the_scan_sees_what_it_should() {
    assert!(uses_raw_surface("let t = device.surface()?;"));
    assert!(uses_raw_surface("device.surface_mut().unwrap()"));
    assert!(uses_raw_surface("DeviceKind::Surface(t) => t,"));
    assert!(!uses_raw_surface("self.surface()"));
    assert!(!uses_raw_surface("// device.surface() in a comment"));
    assert!(!uses_raw_surface("device.surface_view()"));
}
