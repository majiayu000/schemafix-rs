//! Render schema violations as text for the next model turn.

use std::fmt::{self, Write};

use crate::SchemaViolation;

const HEADER: &str = "Your previous output did not match the required JSON schema. \
Fix the problems below and reply with only the corrected JSON value, no prose or code fences.\n\
Problems (JSON Pointer: error):";

pub(crate) struct DisplayHint<'a>(pub(crate) &'a [SchemaViolation]);

impl fmt::Display for DisplayHint<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write_to(f, self.0)
    }
}

pub(crate) fn render(errors: &[SchemaViolation]) -> String {
    let capacity = errors.iter().fold(HEADER.len(), |size, error| {
        size + "\n- : ".len()
            + pointer_display_len(error.path.as_str())
            + diagnostic_display_len(&error.message)
    });
    let mut text = String::with_capacity(capacity);
    write_to(&mut text, errors).expect("writing to a String cannot fail");
    text
}

pub(crate) fn write_to(out: &mut impl Write, errors: &[SchemaViolation]) -> fmt::Result {
    out.write_str(HEADER)?;
    for error in errors {
        write!(out, "\n- {error}")?;
    }
    Ok(())
}

// Match the one-line JSON string representation used by JsonPointer's
// Display for control characters. Ordinary paths are rendered verbatim.
fn pointer_display_len(path: &str) -> usize {
    if path.is_empty() {
        return "(root)".len();
    }
    diagnostic_display_len(path)
}

fn diagnostic_display_len(path: &str) -> usize {
    if !path.bytes().any(|byte| byte < 0x20) {
        return path.len();
    }
    path.len()
        + 2
        + path
            .bytes()
            .map(|byte| match byte {
                b'"' | b'\\' | b'\n' | b'\r' | b'\t' | 8 | 12 => 1,
                0..=31 => 5,
                _ => 0,
            })
            .sum::<usize>()
}
