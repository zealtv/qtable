/// A saved set's text without its `mixer_device: (...)` fields, which format 15 removed along
/// with the Mixer device. Each field goes whole: its line (or lines) and the comma after it.
/// Every other byte stays, so a test can compare what the current writer saves against what an
/// older writer saved, minus the one thing that no longer exists.
pub fn without_mixer_device(text: &str) -> String {
    let mut kept = String::new();
    let mut rest = text;
    while let Some(start) = rest.find("mixer_device: (") {
        // Take the whole line when the field starts it, else only the field itself.
        let line_start = rest[..start].rfind('\n').map_or(0, |i| i + 1);
        let alone = rest[line_start..start].trim().is_empty();
        let from = if alone { line_start } else { start };
        let mut depth = 0;
        let mut end = start;
        for (index, ch) in rest[start..].char_indices() {
            match ch {
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        end = start + index + 1;
                        break;
                    }
                }
                _ => {}
            }
        }
        // The comma and, for a field alone on its line, the line break.
        if rest[end..].starts_with(',') {
            end += 1;
        }
        if alone && rest[end..].starts_with('\n') {
            end += 1;
        }
        kept.push_str(&rest[..from]);
        rest = &rest[end..];
    }
    kept.push_str(rest);
    kept
}
