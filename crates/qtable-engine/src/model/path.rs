//! A track's OSC path: the namespace it adds to its descendants' relative addresses.
use super::*;

/// Empty, or slash-led with no trailing slash (`/kite/3`). Validated on construction and
/// on edit. Loading preserves newly invalid characters for repair, except a brace, which only a
/// Target Path may hold (`refuse_braces`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(into = "String")]
pub struct Path(String);

impl Path {
    /// The empty path, which adds nothing.
    pub const EMPTY: &Path = &Path(String::new());

    pub fn new(path: impl Into<String>) -> ModelResult<Self> {
        let path = Self(path.into());
        path.validate()?;
        Ok(path)
    }

    /// A path no check has passed, as a hand-edited file may hold; `Project::validate` still
    /// checks it.
    #[cfg(test)]
    pub(crate) fn unchecked(path: String) -> Self {
        Self(path)
    }

    pub fn validate(&self) -> ModelResult {
        self.validate_with(validate_address)
    }

    pub(super) fn validate_with(&self, address: fn(&str) -> ModelResult) -> ModelResult {
        Self::validate_text(&self.0, address)
    }

    /// The rules a path's text follows: empty, or `address`'s rules and no trailing slash.
    pub(super) fn validate_text(text: &str, address: fn(&str) -> ModelResult) -> ModelResult {
        if text.is_empty() {
            return Ok(());
        }
        address(text)?;
        require(!text.ends_with('/'), "OSC path must not end with slash")
    }

    /// A path whose text the caller has already checked by its own rules: a Target Path, whose
    /// braces `SurfaceDevice::validate_path` checks against its variables.
    pub(crate) fn checked_by_caller(path: String) -> Self {
        Self(path)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// Typed pieces lead with a slash: empty stays empty, and anything else gains a `/` in
/// front when it lacks one. Validation of the rest stays with the caller.
pub fn lead_with_slash(input: String) -> String {
    if input.is_empty() || input.starts_with('/') {
        input
    } else {
        format!("/{input}")
    }
}

impl TryFrom<String> for Path {
    type Error = ModelError;
    fn try_from(path: String) -> ModelResult<Self> {
        Self::new(path)
    }
}

// Deserialization retains characters accepted by previous releases, while constructors
// and TryFrom keep enforcing the current rules for new values.
impl<'de> Deserialize<'de> for Path {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let path = Self(String::deserialize(deserializer)?);
        path.validate_with(validate_stored_address)
            .map_err(serde::de::Error::custom)?;
        Ok(path)
    }
}

impl From<Path> for String {
    fn from(path: Path) -> Self {
        path.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_empty_and_slash_led_paths() {
        for ok in ["", "/a", "/a/b"] {
            assert_eq!(Path::new(ok).unwrap().as_str(), ok);
        }
    }

    #[test]
    fn rejects_unled_trailing_bare_slash_and_nul() {
        for bad in ["a", "/", "/a/", "/a\0"] {
            assert!(Path::new(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn a_hand_edited_file_with_a_bad_path_fails_on_load() {
        let error = ron::from_str::<Path>("\"a\"").unwrap_err().to_string();
        assert!(error.contains("path must start with a slash"), "{error}");
    }
}
