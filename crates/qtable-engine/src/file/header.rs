//! The format a set file says it is in: its top-level `version`, read before anything else.
use serde::Deserialize;
use serde::de::{DeserializeSeed, Deserializer, IgnoredAny, MapAccess, Visitor};

/// The file's `version`, reading no further than that. A saved file begins with it, and a large one
/// takes seconds to read to its end this way: at each number of a value it skips, ron 0.12 searches
/// ahead for the next `..`, to the end of the file if there is none. ron reads the
/// names and values up to it, so a `version` in a comment, a string or a nested value isn't taken for it.
///
/// None where ron can't read that far. `whole` then says what is wrong, and what follows `version`
/// is still unread, so a caller whose read of the set fails asks `whole` too.
pub(super) fn version(source: &str, options: &ron::Options) -> Option<u32> {
    let mut found = None;
    // Leaving a struct before its end is an error to ron; what was found stands.
    let _ = options.from_str_seed(source, UpToVersion(&mut found));
    found
}

/// The file's `version`, from reading the file to its end.
pub(super) fn whole(source: &str, options: &ron::Options) -> ron::error::SpannedResult<u32> {
    #[derive(Deserialize)]
    struct Header {
        version: u32,
    }
    #[cfg(test)]
    tests::WHOLE.set(tests::WHOLE.get() + 1);
    options
        .from_str::<Header>(source)
        .map(|header| header.version)
}

struct UpToVersion<'a>(&'a mut Option<u32>);

impl<'de> DeserializeSeed<'de> for UpToVersion<'_> {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<(), D::Error> {
        deserializer.deserialize_struct("Header", &["version"], self)
    }
}

impl<'de> Visitor<'de> for UpToVersion<'_> {
    type Value = ();

    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a set file")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut fields: A) -> Result<(), A::Error> {
        #[derive(Deserialize)]
        #[serde(field_identifier, rename_all = "snake_case")]
        enum Field {
            Version,
            #[serde(other)]
            Other,
        }
        while let Some(field) = fields.next_key()? {
            match field {
                Field::Version => {
                    *self.0 = Some(fields.next_value()?);
                    break;
                }
                Field::Other => {
                    fields.next_value::<IgnoredAny>()?;
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::file::{FileError, options, parse, parse_after};
    use std::cell::Cell;
    use std::path::{Path, PathBuf};

    thread_local! {
        /// How many times this thread read a file to its end for its `version`.
        pub(super) static WHOLE: Cell<usize> = const { Cell::new(0) };
    }

    fn version(source: &str) -> Option<u32> {
        super::version(source, &options())
    }

    /// What `parse` gives, and what reading the whole file for its `version` first gives, as text.
    fn both(source: &str) -> [String; 2] {
        let whole = super::whole(source, &options())
            .map_err(FileError::Ron)
            .and_then(|version| parse_after(version, source, &options()));
        [parse(source), whole].map(|read| format!("{read:?}"))
    }

    fn sets(dir: &Path, found: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                sets(&path, found);
            } else if path
                .extension()
                .is_some_and(|e| e == "ron" || e == "qtable" || e == "qpreset")
            {
                found.push(path);
            }
        }
    }

    #[test]
    fn every_kept_file_reads_as_it_does_after_its_whole_header() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut found = Vec::new();
        for dir in ["tests/fixtures", "library", "../../examples"] {
            sets(&root.join(dir), &mut found);
        }
        let mut formats = std::collections::BTreeSet::new();
        for path in found {
            let source = std::fs::read_to_string(&path).unwrap();
            let [read, whole] = both(&source);
            assert!(read == whole, "{}", path.display());
            if read.starts_with("Ok") {
                formats.extend(version(&source));
            }
        }
        assert_eq!(formats, (24..=crate::file::FORMAT_VERSION).collect());
    }

    #[test]
    fn a_good_file_is_not_read_to_its_end_for_its_version() {
        let source = include_str!("../../tests/fixtures/v32-processors.ron");
        WHOLE.set(0);
        parse(source).unwrap();
        assert_eq!(WHOLE.get(), 0);
        assert_eq!(version("(version: 33, project: (tempo: ~~~"), Some(33));
    }

    #[test]
    fn only_the_files_own_version_counts_wherever_it_stands() {
        for (source, own) in [
            ("(version: 33, project: ())", Some(33)),
            ("// version: 7\n(/* version: 8, */ version: 33)", Some(33)),
            ("(r#version: 33)", Some(33)),
            ("#![enable(implicit_some)]\n(version: 33)", Some(33)),
            ("Header(version: 33)", Some(33)),
            (
                "(project: (name: \"version: 7\", version: 8), version: 33)",
                Some(33),
            ),
            ("(project: (version: 8), other: [(version: 9)])", None),
            ("(\"version: 7\": 1, version: 33)", None),
            ("(version: \"33\")", None),
            ("(version: -1)", None),
            ("Other(version: 33)", None),
            ("version: 33", None),
            ("", None),
        ] {
            assert_eq!(version(source), own, "{source}");
        }
    }

    #[test]
    fn a_file_that_cannot_be_read_gives_the_error_it_gave() {
        let good = "(version: 33, project: ())";
        assert!(parse(good).is_ok());
        for source in [
            // Read either way.
            "(project: (), version: 33)",
            "// version: 7\n(version: 33, project: ())",
            // No version, or none that is a number.
            "(project: ())",
            "(project: (version: 33))",
            "(version: \"33\", project: ())",
            "(version: -1, project: ())",
            "(version: 33.5, project: ())",
            "(version: 4294967296, project: ())",
            "(version: 33, version: 33, project: ())",
            "(version: 33, project: (), version: 31)",
            // Another format, and one whose set is broken as well.
            "(version: 34, project: ())",
            "(version: 23, project: ())",
            "(version: 34, project: (tempo: ~~~))",
            "(version: 31, project: (lane_label: 3))",
            // Broken before the version, after it, and at the end.
            "(~~~ version: 33, project: ())",
            "(version: 33, project: (tempo: ~~~))",
            "(version: 33, project: (nothing: 3))",
            "(version: 33, project: (), more: 3)",
            "(version: 33, project: (tempo: (120.0)",
            "(version: 33, project: ()) more",
            "(version: 33, project: (name: \"open))",
            "(version: 33 project: ())",
            "(version: 33)",
            "()",
            "",
        ] {
            let [read, whole] = both(source);
            assert_eq!(read, whole, "{source}");
        }
    }
}
