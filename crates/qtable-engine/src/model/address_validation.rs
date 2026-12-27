//! Literal OSC path validation shared by paths and lanes.
use super::{ModelError, ModelResult, require};

/// Validate one OSC method/container name (not a slash-separated path).
/// OSC 1.0 Address Spaces: https://opensoundcontrol.stanford.edu/spec-1_0.html
pub fn validate_address_part(part: &str) -> ModelResult {
    for character in part.chars() {
        let reason = match character {
            ' ' => Some("space".to_owned()),
            '\0' => Some("NUL".to_owned()),
            '{' | '}' | '#' | '*' | ',' | '/' | '?' | '[' | ']' => Some(format!("'{character}'")),
            _ => None,
        };
        if let Some(reason) = reason {
            return Err(ModelError(format!("path part cannot contain {reason}")));
        }
    }
    Ok(())
}

/// Validate a complete literal address, a Path or an entry's; slashes separate its parts. A brace in one is
/// most likely a variable's, so it says where those go. A message's address says its own
/// (`MessagePath::parse`).
pub fn validate_address(address: &str) -> ModelResult {
    validate_stored_address(address)?;
    for part in address.split('/') {
        validate_address_part(part).map_err(|error| {
            advise_brace(error, || ": a variable goes in the Target Path".into())
        })?;
    }
    Ok(())
}

/// `error` from [`validate_address_part`] with `advice` after it, where the character refused is a brace.
pub(super) fn advise_brace(error: ModelError, advice: impl FnOnce() -> String) -> ModelError {
    match error.0.ends_with("'{'") || error.0.ends_with("'}'") {
        true => ModelError(error.0 + &advice()),
        false => error,
    }
}

/// Previous file rules. New character restrictions must not prevent repairing old sets, with one
/// exception: a brace outside a Target Path is refused on load (`refuse_braces`), since it would
/// reach the wire as text (decided 2026-12-10).
pub(crate) fn validate_stored_address(address: &str) -> ModelResult {
    require(
        address.starts_with('/') && !address.contains('\0'),
        "path must start with a slash and contain no NUL",
    )
}

/// Refuses a brace in a path that isn't a Target Path, naming `place` ("the Path of track
/// \"Chase\""). Only a Target Path places path variables; elsewhere a hand-edited `{x}` would
/// reach the wire as text (refused on load as on edit from 2026-12-10).
pub(crate) fn refuse_braces(text: &str, place: impl FnOnce() -> String) -> ModelResult {
    match text.chars().find(|c| matches!(c, '{' | '}')) {
        None => Ok(()),
        Some(brace) => Err(ModelError(format!(
            "{} holds '{brace}': a variable goes in the Target Path, not here",
            place()
        ))),
    }
}
