//! Literal OSC path validation shared by paths and lanes.
use super::{ModelError, ModelResult, require};

/// Validate one OSC method/container name (not a slash-separated path).
/// OSC 1.0 Address Spaces: https://opensoundcontrol.stanford.edu/spec-1_0.html
pub fn validate_address_part(part: &str) -> ModelResult {
    for character in part.chars() {
        let reason = match character {
            ' ' => Some("space".to_owned()),
            '\0' => Some("NUL".to_owned()),
            '{' | '}' => Some(format!(
                "'{character}': a path variable goes in the Target Path"
            )),
            '#' | '*' | ',' | '/' | '?' | '[' | ']' => Some(format!("'{character}'")),
            _ => None,
        };
        if let Some(reason) = reason {
            return Err(ModelError(format!("path part cannot contain {reason}")));
        }
    }
    Ok(())
}

/// Validate a complete literal address; slashes separate its parts.
pub fn validate_address(address: &str) -> ModelResult {
    validate_stored_address(address)?;
    for part in address.split('/') {
        validate_address_part(part)?;
    }
    Ok(())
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
            "{} holds '{brace}': a path variable goes in the Target Path, not here",
            place()
        ))),
    }
}
