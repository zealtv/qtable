//! Remote mappings on a set that holds each mapping spelling (Gate, Value Scaling, sensitivity,
//! event arguments and the rows before them): the writer saves each spelling, rows read, describe
//! and address their controls, and a version this build does not know is refused. The sets were
//! first written by the format-11 and format-12 writers; their files keep those names.
use qtable_engine::{file, model::*};
use std::path::PathBuf;

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn read(name: &str) -> String {
    std::fs::read_to_string(fixtures().join(name)).unwrap()
}

fn temp(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("qtable-v12-{name}-{}.ron", std::process::id()))
}

#[test]
fn the_writer_saves_each_mapping_spelling() {
    let text = read("v12-mappings.ron");
    for spelling in [
        "mode: Gate,",
        "takeover: ValueScaling,",
        "sensitivity: 2.5,",
        "control: EventArgument(\n                    track: (1),\n                    event: (\n                        device: (1),\n                        key: (\"e_float_slider\"),\n                    ),\n                    field: (\"value\"),\n                ),",
    ] {
        assert!(text.contains(spelling), "{spelling}");
    }
}

#[test]
fn mapping_rows_read_describe_and_address_their_controls() {
    let project = file::load(fixtures().join("v12-mappings.ron")).unwrap();
    project.validate().unwrap();
    // The format-11 rows come first (15 of them).
    let rows = &project.mappings[15..];
    assert_eq!(rows.len(), 10);
    let gates: Vec<_> = rows.iter().filter(|r| r.mode == SourceMode::Gate).collect();
    assert_eq!(gates.len(), 3);
    assert!(
        gates
            .iter()
            .all(|r| r.source.supports_mode(SourceMode::Gate))
    );
    // Invert is Min above Max: a Gate on a switch carries it, and so does a reversed Number.
    assert!(gates.iter().any(|r| r.min > r.max));
    assert!(
        rows.iter()
            .any(|r| r.min > r.max && r.mode == SourceMode::Absolute)
    );
    let scaling: Vec<_> = rows
        .iter()
        .filter(|r| r.takeover == Takeover::ValueScaling)
        .collect();
    // One Value Scaling row, on a CC.
    assert_eq!(scaling.len(), 1);
    assert!(scaling.iter().any(|r| matches!(
        r.source,
        Source::Midi(MidiSource {
            message: MidiMessage::Cc(12),
            ..
        })
    )));
    let sensitivities: Vec<_> = rows
        .iter()
        .map(|r| r.sensitivity)
        .filter(|s| *s != 1.0)
        .collect();
    assert_eq!(sensitivities, [2.5, 0.25]);
    let arguments: Vec<_> = rows
        .iter()
        .filter(|r| matches!(r.control, ControlRef::EventArgument { .. }))
        .collect();
    assert_eq!(arguments.len(), 6);
    for row in arguments {
        assert!(
            describe_control(&project, &row.control).is_some(),
            "{row:?}"
        );
        let address = control_address(&row.control);
        assert_eq!(
            parse_control_address(&address),
            Some(row.control.clone()),
            "{address}"
        );
    }
}

#[test]
fn a_row_at_sensitivity_one_saves_no_sensitivity_line() {
    let text = read("v12-mappings.ron");
    let project = file::load(fixtures().join("v12-mappings.ron")).unwrap();
    let off_standard = project
        .mappings
        .iter()
        .filter(|r| r.sensitivity != 1.0)
        .count();
    let lines = text
        .lines()
        .filter(|l| l.trim_start().starts_with("sensitivity:"))
        .count();
    assert_eq!((off_standard, lines), (2, 2));
    assert!(project.mappings.len() > lines + 10, "most rows sit at 1.0");
}

#[test]
fn a_version_this_build_does_not_know_is_refused_with_its_own_number() {
    let path = temp("future");
    let current = file::FORMAT_VERSION;
    let text = read("v12-mappings.ron").replacen(
        &format!("version: {current},"),
        &format!("version: {},", current + 1),
        1,
    );
    std::fs::write(&path, text).unwrap();
    let message = file::load(&path).unwrap_err().to_string();
    let expected = format!(
        "unsupported project format version {}; this build supports version {current}",
        current + 1
    );
    assert!(message.contains(&expected), "{message}");
    std::fs::remove_file(path).unwrap();
}
